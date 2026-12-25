//! ViperX BS-RoFormer EP317. The model accepts the complex stereo STFT and
//! returns a vocal mask with a different axis order. Preserve the backing
//! timeline by subtracting the reconstructed vocals sample for sample.
mod graph;
mod network;

use super::{RATE, Result};
pub(super) use network::{Layout, Network};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::sync::Arc;

const BANDS: usize = 62;
const FEATURES: usize = 512;
const FFT: usize = 2048;
const BINS: usize = FFT / 2 + 1;
const HOP: usize = 441;
const WINDOW: usize = RATE as usize * 8;
const FRAMES: usize = WINDOW / HOP + 1;
pub(super) const INPUT: [usize; 3] = [1, FRAMES, BINS * 4];
pub(super) const OUTPUT: [usize; 5] = [1, 1, BINS * 2, FRAMES, 2];

// Mirror without duplicating the edge sample. Short clips can require
// several reflections to fill the fixed-size model input.
fn reflect(index: isize, length: usize) -> usize {
    if length <= 1 {
        return 0;
    }
    let period = 2 * (length - 1);
    let at = index.unsigned_abs() % period;
    at.min(period - at)
}

struct Transform {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    hann: Vec<f32>,
    scale: Vec<f32>,
    frame: Vec<Complex32>,
    spectrum: Vec<f32>,
    mask: Vec<f32>,
}

impl Transform {
    fn new() -> Self {
        let mut planner = FftPlanner::new();
        let hann: Vec<_> = (0..FFT)
            .map(|i| (std::f32::consts::PI * i as f32 / FFT as f32).sin().powi(2))
            .collect();
        // This hop does not divide the FFT size. Normalize each output
        // sample by the actual overlap of the analysis and synthesis windows.
        let mut scale = vec![0.; WINDOW + FFT];
        for t in 0..FRAMES {
            for (dest, w) in scale[t * HOP..].iter_mut().zip(&hann) {
                *dest += w * w;
            }
        }
        let scale = scale[FFT / 2..FFT / 2 + WINDOW]
            .iter()
            .map(|energy| 1. / (energy * FFT as f32))
            .collect();
        Self {
            forward: planner.plan_fft_forward(FFT),
            inverse: planner.plan_fft_inverse(FFT),
            hann,
            scale,
            frame: vec![Complex32::default(); FFT],
            spectrum: vec![0.; FRAMES * BINS * 4],
            mask: vec![0.; FRAMES * BINS * 4],
        }
    }

    fn separate(
        &mut self,
        audio: &mut [f32],
        predict: &mut impl FnMut(&mut [f32]) -> Result<()>,
    ) -> Result<()> {
        for t in 0..FRAMES {
            for channel in 0..2 {
                for (i, sample) in self.frame.iter_mut().enumerate() {
                    let pos = reflect((t * HOP + i) as isize - (FFT / 2) as isize, WINDOW);
                    *sample = Complex32::new(audio[2 * pos + channel] * self.hann[i], 0.);
                }
                self.forward.process(&mut self.frame);
                for (bin, value) in self.frame[..BINS].iter().enumerate() {
                    let k = (t * BINS + bin) * 4 + 2 * channel;
                    self.spectrum[k] = value.re;
                    self.spectrum[k + 1] = value.im;
                }
            }
        }
        self.mask.copy_from_slice(&self.spectrum);
        predict(&mut self.mask)?;
        for t in 0..FRAMES {
            for channel in 0..2 {
                for bin in 0..BINS {
                    let k = (t * BINS + bin) * 4 + 2 * channel;
                    let j = ((bin * 2 + channel) * FRAMES + t) * 2;
                    let vocal = Complex32::new(self.spectrum[k], self.spectrum[k + 1])
                        * Complex32::new(self.mask[j], self.mask[j + 1]);
                    self.frame[bin] = vocal;
                    if bin != 0 && bin != FFT / 2 {
                        self.frame[FFT - bin] = vocal.conj();
                    }
                }
                self.inverse.process(&mut self.frame);
                for (i, value) in self.frame.iter().enumerate() {
                    let Some(at) = (t * HOP + i).checked_sub(FFT / 2) else {
                        continue;
                    };
                    if at < WINDOW {
                        audio[2 * at + channel] -= value.re * self.hann[i] * self.scale[at];
                    }
                }
            }
        }
        Ok(())
    }
}

pub(super) struct Separator {
    transform: Transform,
    input: Vec<f32>,
    window: Vec<f32>,
    tail: Vec<f32>,
    offset: usize,
}

impl Separator {
    pub(super) fn new() -> Self {
        Self {
            transform: Transform::new(),
            input: Vec::new(),
            window: vec![0.; 2 * WINDOW],
            tail: Vec::new(),
            offset: 0,
        }
    }

    // Eight-second windows advance by four seconds. The first and last
    // 0.8 seconds carry a linear fade before normalizing the overlap.
    pub(super) fn push(
        &mut self,
        block: &[f32],
        mut predict: impl FnMut(&mut [f32]) -> Result<()>,
        mut write: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<()> {
        const STEP: usize = WINDOW / 2;
        const FADE: usize = WINDOW / 10;
        self.input.extend_from_slice(block);
        let end = block.is_empty();
        while self.offset < self.input.len() / 2 {
            let frames = self.input.len() / 2;
            let remaining = frames - self.offset;
            if !end && remaining < WINDOW {
                break;
            }
            // One prediction suffices for a clip shorter than a window.
            let short = self.tail.is_empty() && remaining < WINDOW;
            let first = self.tail.is_empty() && !short;
            let start = if first {
                -(STEP as isize)
            } else {
                self.offset as isize
            };
            for (i, frame) in self.window.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let at = reflect(start + i as isize, frames);
                frame.copy_from_slice(&self.input[2 * at..2 * at + 2]);
            }
            self.transform.separate(&mut self.window, &mut predict)?;
            if short {
                self.input.clear();
                return write(&self.window[..2 * remaining]);
            }
            if !first {
                let count = remaining.min(STEP);
                for i in 0..count {
                    let incoming = i.min(FADE) as f32;
                    let outgoing = (STEP - 1 - i).min(FADE) as f32;
                    let blend = incoming / (incoming + outgoing);
                    for k in [2 * i, 2 * i + 1] {
                        self.window[k] = self.tail[k] * (1. - blend) + self.window[k] * blend;
                    }
                }
                write(&self.window[..2 * count])?;
                // Keep one step of original audio to reflect across EOF.
                self.input.drain(..2 * self.offset);
                self.offset = count;
            }
            self.tail.clear();
            self.tail.extend_from_slice(&self.window[2 * STEP..]);
        }
        Ok(())
    }
}

#[test]
fn stereo_vocal_mask_preserves_timing_through_overlap_and_padding() -> Result<()> {
    // Remove only the right channel. Check every frame including the
    // mirrored boundaries, overlap regions and final partial block.
    let mut input = Vec::new();
    for i in 0..WINDOW + 17 {
        input.extend([i as f32 % 103. / 103., (i as f32 * 0.1).cos()]);
    }
    let mut output = Vec::new();
    let mut separator = Separator::new();
    let mut predictions = 0;
    for block in input.chunks(8192).chain([&[][..]]) {
        separator.push(
            block,
            |data| {
                predictions += 1;
                data.fill(0.);
                for bin in data.as_chunks_mut::<{ FRAMES * 4 }>().0 {
                    for mask in bin[FRAMES * 2..].as_chunks_mut::<2>().0 {
                        mask[0] = 1.;
                    }
                }
                Ok(())
            },
            |samples| {
                output.extend_from_slice(samples);
                Ok(())
            },
        )?;
    }
    assert_eq!(predictions, 4);
    assert_eq!(input.len(), output.len());
    for (source, result) in input
        .as_chunks::<2>()
        .0
        .iter()
        .zip(output.as_chunks::<2>().0)
    {
        assert!((source[0] - result[0]).abs() < 1e-5);
        assert!(result[1].abs() < 1e-5);
    }
    Ok(())
}
