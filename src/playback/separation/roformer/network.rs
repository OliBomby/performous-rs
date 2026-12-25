//! Use one session per transformer axis and worker. With device bindings the GPU
//! also runs the encoder and decoder. The host-transfer paths keep those on
//! the CPU for providers without compatible device memory.
use super::super::{DecoderStop, available_threads, inference_threads};
use super::{
    BANDS, FEATURES, FRAMES, INPUT, Result,
    graph::{BAND_GROUPS, Export, FRAME_GROUPS},
};
use ort::memory::{AllocationDevice, AllocatorType, MemoryType};
use ort::{
    memory::MemoryInfo,
    session::{IoBinding, Session, SessionInputValue, builder::SessionBuilder},
    value::{DynValue, Tensor, TensorRef},
};
use std::{path::Path, sync::Mutex, thread};

const PAIRS: usize = 12;
const ACTIVATIONS: usize = BANDS * FRAMES * FEATURES;
// One time-attention matrix is [4, 8, 801, 801] (~78 MiB) instead of
// [62, 8, 801, 801] (~1.19 GiB). The frequency pass divides 801 frames evenly.
const TIME_BATCH: usize = 4;
const FREQ_BATCH: usize = 89;

// Keep batch sizing independent of device I/O. Some DirectML drivers
// pass the reference check only with CPU encoding, decoding and transpose.
#[derive(Clone, Copy)]
pub(in crate::playback::separation) enum Layout {
    Small,
    Parallel,
    #[cfg(any(windows, test))]
    Wide,
    #[cfg(any(windows, test))]
    Fused,
    #[cfg(any(windows, test))]
    Tiled(AllocationDevice),
}

impl Layout {
    fn batches(self) -> (usize, usize) {
        match self {
            Self::Small => (TIME_BATCH, FREQ_BATCH),
            // A worker processes an entire attention sequence. Small
            // independent batches keep its intermediate tensors cacheable.
            Self::Parallel => (1, 3),
            #[cfg(any(windows, test))]
            Self::Wide | Self::Fused | Self::Tiled(_) => {
                (BANDS / BAND_GROUPS, FRAMES / FRAME_GROUPS)
            }
        }
    }

    pub(super) fn device(self) -> Option<AllocationDevice> {
        match self {
            #[cfg(any(windows, test))]
            Self::Fused => Some(AllocationDevice::DIRECTML),
            #[cfg(any(windows, test))]
            Self::Tiled(device) => Some(device),
            _ => None,
        }
    }

    pub(super) fn fused(self) -> bool {
        #[cfg(any(windows, test))]
        {
            matches!(self, Self::Fused | Self::Parallel)
        }
        #[cfg(not(any(windows, test)))]
        matches!(self, Self::Parallel)
    }
}

pub(in crate::playback::separation) struct Network {
    layout: Layout,
    memory: Option<MemoryInfo>,
    encoder: Session,
    time: Vec<Session>,
    frequency: Vec<Session>,
    decoder: Session,
    parameters: Vec<Vec<Tensor<f32>>>,
}

fn check_stop(stop: &DecoderStop) -> Result<()> {
    if stop.stopped() {
        return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
    }
    Ok(())
}

impl Network {
    pub(in crate::playback::separation) fn load(
        path: &Path,
        mut cpu: SessionBuilder,
        mut device: SessionBuilder,
        layout: Layout,
        stop: &DecoderStop,
    ) -> Result<Self> {
        let export = Export::read(path)?;
        let mut parameters = Vec::new();
        for layer in 0..PAIRS * 2 {
            check_stop(stop)?;
            parameters.push(export.parameters(layer)?);
        }
        let memory = layout
            .device()
            .map(|d| MemoryInfo::new(d, 0, AllocatorType::Device, MemoryType::Default))
            .transpose()?;
        let tiled = memory.is_some();
        let endpoints = if tiled { &mut device } else { &mut cpu };
        let encoder = endpoints.commit_from_memory(&export.encoder(tiled)?)?;
        check_stop(stop)?;
        let decoder = endpoints.commit_from_memory(&export.decoder(tiled)?)?;
        check_stop(stop)?;
        let (bands, frames) = layout.batches();
        let workers = if matches!(layout, Layout::Parallel) {
            // Distribute independent sequences across background workers.
            // Keep each session single-threaded and reuse its scratch arena.
            device = Session::builder()?
                .with_independent_thread_pool()?
                .with_intra_threads(1)?
                .with_execution_providers([ort::ep::CPU::default()
                    .with_arena_allocator(true)
                    .build()])?;
            inference_threads(available_threads(), 8)
        } else {
            1
        };
        let mut sessions = |axis, batch| -> Result<Vec<Session>> {
            let graph = export.transformer(axis, batch, layout)?;
            (0..workers)
                .map(|_| {
                    check_stop(stop)?;
                    Ok(device.commit_from_memory(&graph)?)
                })
                .collect()
        };
        let time = sessions(0, bands)?;
        let frequency = sessions(1, frames)?;
        Ok(Self {
            layout,
            memory,
            encoder,
            time,
            frequency,
            decoder,
            parameters,
        })
    }

    pub(in crate::playback::separation) fn run(
        &mut self,
        spectrum: &[f32],
        stop: &DecoderStop,
    ) -> Result<DynValue> {
        if let Some(memory) = &self.memory {
            let mut tiles = {
                let input = TensorRef::from_array_view((INPUT, spectrum))?;
                let mut binding = self.encoder.create_binding()?;
                binding.bind_input("input", &input)?;
                run_bound(&mut self.encoder, &mut binding, memory)?
            };
            for (i, weights) in self.parameters.iter().enumerate() {
                let (session, groups) = if i % 2 == 0 {
                    (&mut self.time[0], BAND_GROUPS)
                } else {
                    (&mut self.frequency[0], FRAME_GROUPS)
                };
                tiles = run_layer(session, memory, &tiles, groups, weights, stop)?;
            }
            check_stop(stop)?;
            let inputs: Vec<_> = tiles.iter().map(SessionInputValue::from).collect();
            return Ok(self
                .decoder
                .run(inputs.as_slice())?
                .into_iter()
                .next()
                .ok_or("Missing mask")?
                .1);
        }
        let input = TensorRef::from_array_view((INPUT, spectrum))?;
        let mut current = {
            let encoded = self.encoder.run(ort::inputs![input])?;
            let (_, values) = encoded[0].try_extract_tensor::<f32>()?;
            if values.len() != ACTIVATIONS {
                return Err("Invalid BS-RoFormer encoder output".into());
            }
            values.to_vec()
        };
        let mut next = vec![0.; ACTIVATIONS];
        let (bands, frames) = self.layout.batches();
        for (i, weights) in self.parameters.iter().enumerate() {
            let (sessions, batch, width) = if i % 2 == 0 {
                (&mut self.time, bands, FRAMES)
            } else {
                (&mut self.frequency, frames, BANDS)
            };
            host_layer(
                sessions,
                &current,
                &mut next,
                [batch, width],
                weights,
                i + 1 == self.parameters.len(),
                stop,
            )?;
            std::mem::swap(&mut current, &mut next);
        }
        check_stop(stop)?;
        let input = TensorRef::from_array_view(([FRAMES, BANDS, FEATURES], &*current))?;
        Ok(self
            .decoder
            .run(ort::inputs![input])?
            .into_iter()
            .next()
            .ok_or("Missing mask")?
            .1)
    }
}

// Workers share read-only activations and weights. Only the short scatter
// into the next axis is serialized. No worker holds a lock during inference.
fn host_layer(
    sessions: &mut [Session],
    current: &[f32],
    next: &mut [f32],
    [batch, width]: [usize; 2],
    weights: &[Tensor<f32>],
    last: bool,
    stop: &DecoderStop,
) -> Result<()> {
    let rows = ACTIVATIONS / (width * FEATURES);
    let block = batch * width * FEATURES;
    let chunks = Mutex::new(current.chunks(block).enumerate());
    let next = Mutex::new(next);
    let work = |session: &mut Session| -> Result<()> {
        loop {
            check_stop(stop)?;
            let Some((j, chunk)) = chunks.lock().unwrap().next() else {
                return Ok(());
            };
            // Padding cannot affect other rows because attention operates along width alone.
            let mut padded;
            let data = if chunk.len() == block {
                chunk
            } else {
                padded = vec![0.; block];
                padded[..chunk.len()].copy_from_slice(chunk);
                &padded
            };
            let input = TensorRef::from_array_view(([batch, width, FEATURES], data))?;
            let mut inputs = Vec::<SessionInputValue>::with_capacity(weights.len() + 1);
            inputs.push(input.into());
            inputs.extend(weights.iter().map(SessionInputValue::from));
            let outputs = session.run(inputs.as_slice())?;
            let (_, values) = outputs[0].try_extract_tensor::<f32>()?;
            if values.len() != block {
                return Err("Invalid BS-RoFormer transformer output".into());
            }
            let mut next = next.lock().unwrap();
            if last {
                let start = j * block;
                next[start..start + chunk.len()].copy_from_slice(&values[..chunk.len()]);
            } else {
                transpose(&values[..chunk.len()], &mut next, j * batch, rows, width);
            }
        }
    };
    let (main, others) = sessions.split_first_mut().ok_or("Missing transformer")?;
    if others.is_empty() {
        return work(main);
    }
    thread::scope(|scope| {
        let mut jobs = Vec::new();
        for session in others {
            jobs.push(thread::Builder::new().spawn_scoped(scope, || {
                crate::playback::loudness::performous_background_thread();
                work(session).map_err(|e| e.to_string())
            })?);
        }
        work(main)?;
        for job in jobs {
            job.join().map_err(|_| "BS-RoFormer worker panicked")??;
        }
        Ok(())
    })
}

// Request fresh outputs for each row so the next run cannot overwrite
// tiles that the next layer still needs. Only two adjacent grids are live.
fn run_bound(
    session: &mut Session,
    binding: &mut IoBinding,
    memory: &MemoryInfo,
) -> Result<Vec<DynValue>> {
    binding.clear_outputs();
    for output in session.outputs() {
        binding.bind_output_to_device(output.name(), memory)?;
    }
    Ok(session
        .run_binding(binding)?
        .into_iter()
        .map(|(_, v)| v)
        .collect())
}

fn run_layer(
    session: &mut Session,
    memory: &MemoryInfo,
    tiles: &[DynValue],
    groups: usize,
    weights: &[Tensor<f32>],
    stop: &DecoderStop,
) -> Result<Vec<DynValue>> {
    let count = tiles.len() / groups;
    if count == 0
        || count * groups != tiles.len()
        || session.inputs().len() != count + weights.len()
        || session.outputs().len() != count
    {
        return Err("Invalid BS-RoFormer tile layout".into());
    }
    let mut binding = session.create_binding()?;
    // The old host path submitted 8.74 GB across 300 calls per window.
    // Bind each layer's weights once for all its rows.
    for (input, weight) in session.inputs()[count..].iter().zip(weights) {
        binding.bind_input(input.name(), weight)?;
    }
    let mut columns: Vec<Vec<DynValue>> = (0..count).map(|_| Vec::with_capacity(groups)).collect();
    for row in tiles.chunks(count) {
        check_stop(stop)?;
        for (input, tile) in session.inputs().iter().zip(row) {
            binding.bind_input(input.name(), tile)?;
        }
        let outputs = run_bound(session, &mut binding, memory)?;
        for (column, tile) in columns.iter_mut().zip(outputs) {
            column.push(tile);
        }
    }
    Ok(columns.into_iter().flatten().collect())
}

// Transpose the band/frame axes, preserving each 512-feature vector.
fn transpose(src: &[f32], dst: &mut [f32], start: usize, rows: usize, width: usize) {
    let dst = dst.as_chunks_mut::<FEATURES>().0;
    for (i, vector) in src.as_chunks::<FEATURES>().0.iter().enumerate() {
        dst[(i % width) * rows + start + i / width].copy_from_slice(vector);
    }
}

#[test]
fn batched_transpose_preserves_the_final_partial_batch() {
    // Use the real band count so the last batch has only two valid rows.
    let width = 3;
    let data: Vec<_> = (0..BANDS * width * FEATURES).map(|i| i as f32).collect();
    let mut dst = vec![0.; data.len()];
    for (i, batch) in data.chunks(TIME_BATCH * width * FEATURES).enumerate() {
        transpose(batch, &mut dst, i * TIME_BATCH, BANDS, width);
    }
    for (idx, vector) in dst.as_chunks::<FEATURES>().0.iter().enumerate() {
        let start = ((idx % BANDS) * width + idx / BANDS) * FEATURES;
        assert_eq!(vector, &data[start..start + FEATURES]);
    }
}
