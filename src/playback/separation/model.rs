#[cfg(windows)]
mod directml;

use super::{DecoderStop, OffVocalModel, Result, Status, mdx, roformer};
use super::{Level, System, record_message};
use ort::{ep, ep::ExecutionProvider, session::Session, value::TensorRef};
use std::path::{Path, PathBuf};

enum Sessions {
    Mdx(Session),
    BsRoformer(Box<roformer::Network>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Cpu,
    ParallelCpu,
    Gpu,
    #[cfg(any(windows, test))]
    FusedDirectML(i32),
    #[cfg(any(windows, test))]
    TiledDirectML(i32),
    #[cfg(any(windows, test))]
    WideDirectML(i32),
    #[cfg(test)]
    TiledCpu,
    #[cfg(test)]
    WideCpu,
}

// Do not spend another full test window on a path that already returned
// incorrect results for this adapter. Allocation failures remain retryable.
#[cfg(windows)]
static INACCURATE: std::sync::Mutex<Vec<Backend>> = std::sync::Mutex::new(Vec::new());

impl Backend {
    fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::ParallelCpu => "CPU, parallel",
            Self::Gpu => "GPU, small batches",
            #[cfg(any(windows, test))]
            Self::FusedDirectML(_) => "GPU, mixed precision",
            #[cfg(any(windows, test))]
            Self::TiledDirectML(_) => "GPU, tiled",
            #[cfg(any(windows, test))]
            Self::WideDirectML(_) => "GPU, large batches",
            #[cfg(test)]
            Self::WideCpu | Self::TiledCpu => "CPU test",
        }
    }

    fn preferred(_kind: OffVocalModel) -> Self {
        #[cfg(windows)]
        if _kind == OffVocalModel::BsRoformer
            && let Some(adapter) = directml::adapter()
        {
            let skipped = INACCURATE.lock().unwrap_or_else(|e| e.into_inner());
            return Self::for_adapter(adapter, &skipped);
        }
        Self::Gpu
    }

    #[cfg(any(windows, test))]
    fn for_adapter(index: i32, skipped: &[Self]) -> Self {
        [
            Self::FusedDirectML(index),
            Self::TiledDirectML(index),
            Self::WideDirectML(index),
        ]
        .into_iter()
        .find(|candidate| !skipped.contains(candidate))
        .unwrap_or(Self::Gpu)
    }

    fn fallback(self) -> Option<Self> {
        match self {
            #[cfg(any(windows, test))]
            Self::FusedDirectML(index) => Some(Self::TiledDirectML(index)),
            #[cfg(any(windows, test))]
            Self::TiledDirectML(index) => Some(Self::WideDirectML(index)),
            #[cfg(any(windows, test))]
            Self::WideDirectML(_) => Some(Self::Gpu),
            Self::Gpu => Some(Self::ParallelCpu),
            Self::ParallelCpu => Some(Self::Cpu),
            _ => None,
        }
    }

    fn layout(self) -> roformer::Layout {
        use roformer::Layout;
        match self {
            Self::ParallelCpu => Layout::Parallel,
            #[cfg(any(windows, test))]
            Self::FusedDirectML(_) => Layout::Fused,
            #[cfg(any(windows, test))]
            Self::TiledDirectML(_) => Layout::Tiled(ort::memory::AllocationDevice::DIRECTML),
            #[cfg(any(windows, test))]
            Self::WideDirectML(_) => Layout::Wide,
            #[cfg(test)]
            Self::TiledCpu => Layout::Tiled(ort::memory::AllocationDevice::CPU),
            #[cfg(test)]
            Self::WideCpu => Layout::Wide,
            _ => Layout::Small,
        }
    }
}

pub(super) struct Model {
    path: PathBuf,
    kind: OffVocalModel,
    sessions: Option<Sessions>,
    backend: Backend,
}

fn load(
    path: &Path,
    kind: OffVocalModel,
    backend: Backend,
    stop: &DecoderStop,
) -> Result<Sessions> {
    let builder = Session::builder()?.with_memory_pattern(false)?;
    if kind == OffVocalModel::Mdx && backend == Backend::ParallelCpu {
        // MDX runs one large convolution graph. Give it a separate pool so
        // it can scale past the shared transformer pool without spinning
        // between windows. The arena alone can reuse its fixed-size buffers.
        let threads = super::inference_threads(super::available_threads(), 12);
        let session = builder
            .with_independent_thread_pool()?
            .with_intra_threads(threads)?
            .with_intra_op_spinning(false)?
            .with_execution_providers([ep::CPU::default().with_arena_allocator(true).build()])?
            .commit_from_file(path)?;
        return Ok(Sessions::Mdx(session));
    }
    // Release intermediate feature maps between blocks, including any
    // operations that an accelerator delegates to the CPU.
    let cpu = ep::CPU::default().with_arena_allocator(false).build();
    let host = builder.clone().with_execution_providers([cpu.clone()])?;
    let accelerated = backend != Backend::ParallelCpu && backend.fallback().is_some();
    let mut builder = if accelerated {
        #[cfg(windows)]
        let device = match backend {
            Backend::FusedDirectML(index)
            | Backend::TiledDirectML(index)
            | Backend::WideDirectML(index) => ep::DirectML::default().with_device_id(index),
            _ => ep::DirectML::default(),
        };
        #[cfg(target_os = "macos")]
        let device = ep::CoreML::default();
        #[cfg(not(any(windows, target_os = "macos")))]
        let device = ep::CUDA::default();
        if !device.is_available()? {
            return Err("No GPU provider".into());
        }
        builder
            .with_parallel_execution(false)?
            .with_execution_providers([device.build().error_on_failure(), cpu])?
    } else {
        host.clone()
    };
    match kind {
        OffVocalModel::Mdx => Ok(Sessions::Mdx(builder.commit_from_file(path)?)),
        OffVocalModel::BsRoformer => {
            let mut sessions = Sessions::BsRoformer(Box::new(roformer::Network::load(
                path,
                host,
                builder,
                backend.layout(),
                stop,
            )?));
            if accelerated {
                let start = std::time::Instant::now();
                let error = mask_error(&mut sessions, stop)?;
                if error > 0.1 {
                    #[cfg(windows)]
                    if matches!(
                        backend,
                        Backend::FusedDirectML(_)
                            | Backend::TiledDirectML(_)
                            | Backend::WideDirectML(_)
                    ) {
                        INACCURATE
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(backend);
                    }
                    return Err(format!(
                        "Inaccurate BS-RoFormer vocal mask (relative error {error:.5}, limit 0.1)"
                    )
                    .into());
                }
                record_message(
                    System::Audio,
                    Level::Info,
                    format!(
                        "BS-RoFormer {backend:?} completed the 8 s test window in {:.2} s (relative error {error:.5})",
                        start.elapsed().as_secs_f32()
                    ),
                );
            }
            Ok(sessions)
        }
    }
}

fn infer(sessions: &mut Sessions, spectrum: &mut [f32], stop: &DecoderStop) -> Result<()> {
    let (output, output_shape): (_, &[usize]) = match sessions {
        Sessions::Mdx(session) => {
            let input = TensorRef::from_array_view((mdx::SHAPE, &*spectrum))?;
            (
                session
                    .run(ort::inputs![input])?
                    .into_iter()
                    .next()
                    .ok_or("Missing output")?
                    .1,
                &mdx::SHAPE,
            )
        }
        Sessions::BsRoformer(network) => (network.run(spectrum, stop)?, &roformer::OUTPUT),
    };
    let (shape, values) = output.try_extract_tensor::<f32>()?;
    if !shape
        .iter()
        .copied()
        .eq(output_shape.iter().map(|&n| n as i64))
        || values.len() != spectrum.len()
        || !values.iter().all(|x| x.is_finite())
    {
        return Err("Invalid separation model output".into());
    }
    spectrum.copy_from_slice(values);
    Ok(())
}

impl Model {
    pub(super) fn open(path: PathBuf, kind: OffVocalModel, status: &Status) -> Result<Self> {
        let mut model = Self {
            path,
            kind,
            sessions: None,
            backend: Backend::preferred(kind),
        };
        model.initialize(status)?;
        Ok(model)
    }

    fn retry(&mut self, error: Box<dyn std::error::Error>, stop: &DecoderStop) -> Result<()> {
        let Some(next) = self.backend.fallback().filter(|_| !stop.stopped()) else {
            return Err(error);
        };
        record_message(
            System::Audio,
            Level::Debug,
            format!(
                "{:?} {:?} failed ({error}), retrying with {next:?}",
                self.kind, self.backend
            ),
        );
        self.sessions = None;
        self.backend = next;
        Ok(())
    }

    fn initialize(&mut self, status: &Status) -> Result<()> {
        let stop = &status.stop;
        loop {
            if self.kind == OffVocalModel::BsRoformer {
                *status.device.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(self.backend.label());
            }
            match load(&self.path, self.kind, self.backend, stop) {
                Ok(sessions) => {
                    self.sessions = Some(sessions);
                    return Ok(());
                }
                Err(error) => self.retry(error, stop)?,
            }
        }
    }

    pub(super) fn predict(&mut self, spectrum: &mut [f32], status: &Status) -> Result<()> {
        let stop = &status.stop;
        // Only a valid result changes the spectrum. Free a failed device's
        // sessions before retrying the same window with a smaller working set.
        loop {
            let sessions = self.sessions.as_mut().ok_or("Missing separation model")?;
            match infer(sessions, spectrum, stop) {
                Ok(()) => return Ok(()),
                Err(error) => self.retry(error, stop)?,
            }
            self.initialize(status)?;
        }
    }
}

// Some DirectML drivers return finite but incorrect EP317 masks. Probe
// the provider with a reproducible input before entrusting it with audio.
// These are real components sampled from the pinned model's CPU output.
fn mask_error(sessions: &mut Sessions, stop: &DecoderStop) -> Result<f32> {
    const REFERENCE: [f32; 17] = [
        0.000434, 0.000043, 0.000005, 0.000008, 0.000047, 0.000263, 0.000015, 0.002865, 0.000026,
        0.087830, 0.428565, 0.889489, 0.810934, 0.614753, 0.876133, 0.956291, 0.924892,
    ];
    let data = probe_mask(sessions, stop)?;
    let error: f32 = data
        .iter()
        .step_by(205226)
        .zip(REFERENCE)
        .map(|(x, expected)| (x - expected).powi(2))
        .sum();
    let power: f32 = REFERENCE.iter().map(|x| x * x).sum();
    Ok((error / power).sqrt())
}

fn probe_mask(sessions: &mut Sessions, stop: &DecoderStop) -> Result<Vec<f32>> {
    let mut seed = 154752u32;
    let len = match sessions {
        Sessions::Mdx(_) => mdx::SHAPE.iter().product(),
        Sessions::BsRoformer(_) => roformer::INPUT.iter().product(),
    };
    let mut data = vec![0f32; len];
    for x in &mut data {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        *x = (seed as f32 / u32::MAX as f32 - 0.5) * 2.;
    }
    infer(sessions, &mut data, stop)?;
    Ok(data)
}

#[test]
#[ignore = "downloads the pinned ONNX runtime and BS-RoFormer weights"]
fn cpu_matches_reference_mask() -> Result<()> {
    check_cpu(Backend::Cpu)
}

#[test]
#[ignore = "downloads the pinned ONNX runtime and BS-RoFormer weights"]
fn tiled_graph_matches_reference_mask() -> Result<()> {
    check_cpu(Backend::TiledCpu)
}

#[test]
#[ignore = "downloads the pinned ONNX runtime and BS-RoFormer weights"]
fn wide_batches_match_reference_mask() -> Result<()> {
    check_cpu(Backend::WideCpu)
}

#[test]
fn directml_fallback_keeps_the_adapter_and_batch_size_before_reducing_memory() {
    let fused = Backend::FusedDirectML(2);
    let tiled = Backend::TiledDirectML(2);
    let wide = tiled.fallback().unwrap();
    assert_eq!(Backend::for_adapter(2, &[]), fused);
    assert_eq!(fused.fallback(), Some(tiled));
    assert_eq!(Backend::for_adapter(2, &[fused]), tiled);
    assert_eq!(Backend::for_adapter(2, &[fused, tiled]), wide);
    assert_eq!(Backend::for_adapter(2, &[fused, tiled, wide]), Backend::Gpu);
    assert_eq!(Backend::for_adapter(1, &[fused]), Backend::FusedDirectML(1));
    assert_eq!(wide, Backend::WideDirectML(2));
    assert_eq!(wide.fallback(), Some(Backend::Gpu));
    assert_eq!(Backend::Gpu.fallback(), Some(Backend::ParallelCpu));
    assert_eq!(Backend::ParallelCpu.fallback(), Some(Backend::Cpu));
    assert_eq!(Backend::Cpu.fallback(), None);
}

#[cfg(test)]
fn check_cpu(backend: Backend) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = std::env::var_os("PERFORMOUS_TEST_MODEL_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.path().to_owned())
        .join("separation/1.24.2");
    let stop = DecoderStop::default();
    let kind = OffVocalModel::BsRoformer;
    let path = super::assets::prepare(&cache, kind, &stop)?;
    let mut sessions = load(&path, kind, backend, &stop)?;
    let error = mask_error(&mut sessions, &stop)?;
    assert!(error < 0.001, "relative mask error {error}");
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires a DirectML GPU and the pinned BS-RoFormer assets"]
fn fused_directml_matches_full_cpu_mask() -> Result<()> {
    let adapter = directml::adapter().ok_or("No DirectML adapter with 6 GiB available")?;
    check_full_output(
        OffVocalModel::BsRoformer,
        Backend::FusedDirectML(adapter),
        0.01,
    )
}

#[test]
#[ignore = "downloads the pinned ONNX runtime and BS-RoFormer weights"]
fn parallel_cpu_matches_full_cpu_mask() -> Result<()> {
    check_full_output(OffVocalModel::BsRoformer, Backend::ParallelCpu, 0.0001)
}

#[test]
#[ignore = "downloads the pinned ONNX runtime and MDX-Net weights"]
fn mdx_parallel_cpu_matches_reference() -> Result<()> {
    check_full_output(OffVocalModel::Mdx, Backend::ParallelCpu, 0.00001)
}

#[cfg(test)]
fn check_full_output(kind: OffVocalModel, backend: Backend, tolerance: f64) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = std::env::var_os("PERFORMOUS_TEST_MODEL_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.path().to_owned())
        .join("separation/1.24.2");
    let stop = DecoderStop::default();
    let path = super::assets::prepare(&cache, kind, &stop)?;
    // Load the provider directly so a fallback cannot silently pass this test.
    let actual = {
        let start = std::time::Instant::now();
        let mut sessions = load(&path, kind, backend, &stop)?;
        eprintln!("{backend:?} initialization: {:?}", start.elapsed());
        let start = std::time::Instant::now();
        let mask = probe_mask(&mut sessions, &stop)?;
        eprintln!("{kind:?} {backend:?} window: {:?}", start.elapsed());
        mask
    };
    let mut sessions = load(&path, kind, Backend::Cpu, &stop)?;
    let start = std::time::Instant::now();
    let cpu = probe_mask(&mut sessions, &stop)?;
    eprintln!("{kind:?} reference CPU window: {:?}", start.elapsed());
    let error: f64 = cpu
        .iter()
        .zip(actual)
        .map(|(x, y)| f64::from(x - y).powi(2))
        .sum();
    let power: f64 = cpu.iter().map(|&x| f64::from(x).powi(2)).sum();
    let relative = (error / power).sqrt();
    eprintln!("Full output relative error: {relative:.6}");
    assert!(relative < tolerance);
    Ok(())
}
