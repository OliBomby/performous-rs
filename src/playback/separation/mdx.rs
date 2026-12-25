//! UVR MDX-Net Inst HQ 3. The network predicts the complex instrumental
//! spectrum directly, in left real/imaginary, right real/imaginary order.
use super::Result;
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::sync::Arc;

const FFT: usize = 6144;
const BINS: usize = FFT / 2;
const HOP: usize = 1024;
const FRAMES: usize = 256;
const PLANE: usize = BINS * FRAMES;
pub(super) const SHAPE: [usize; 4] = [1, 4, BINS, FRAMES];

// Keep the central part of each prediction, with context on both ends.
// All offsets below count stereo frames, not interleaved samples.
const WINDOW: usize = (FRAMES - 1) * HOP + FFT;
const MARGIN: usize = 16 * HOP;
const BLEND: usize = 8 * HOP;
const STEP: usize = WINDOW - 2 * MARGIN - BLEND;

pub(super) struct Separator {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    hann: Vec<f32>,
    frame: Vec<Complex32>,
    scratch: Vec<Complex32>,
    spectrum: Vec<f32>,
    input: Vec<f32>,
    output: Vec<f32>,
    tail: Vec<f32>,
}

impl Separator {
    pub(super) fn new() -> Self {
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(FFT);
        let inverse = planner.plan_fft_inverse(FFT);
        let scratch_len = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        Self {
            forward,
            inverse,
            hann: (0..FFT)
                .map(|i| (std::f32::consts::PI * i as f32 / FFT as f32).sin().powi(2))
                .collect(),
            frame: vec![Complex32::default(); FFT],
            scratch: vec![Complex32::default(); scratch_len],
            spectrum: vec![0.; 4 * PLANE],
            input: vec![0.; 2 * MARGIN],
            output: vec![0.; 2 * WINDOW],
            tail: Vec::new(),
        }
    }

    fn analyze(&mut self) {
        for plane in self.spectrum.as_chunks_mut::<PLANE>().0 {
            plane[..3 * FRAMES].fill(0.);
        }
        for channel in 0..2 {
            for t in 0..FRAMES {
                for (i, v) in self.frame.iter_mut().enumerate() {
                    *v = Complex32::new(self.input[2 * (t * HOP + i) + channel] * self.hann[i], 0.);
                }
                self.forward
                    .process_with_scratch(&mut self.frame, &mut self.scratch);
                // UVR omits Nyquist and suppresses the lowest three bins.
                for (f, bin) in self.frame[..BINS].iter().enumerate().skip(3) {
                    let k = channel * 2 * PLANE + f * FRAMES + t;
                    self.spectrum[k] = bin.re;
                    self.spectrum[k + PLANE] = bin.im;
                }
            }
        }
    }

    fn synthesize(&mut self) {
        self.output.fill(0.);
        // Six overlapping periodic Hann windows have a constant squared
        // sum of 6 * 3/8 throughout the retained interior.
        const SCALE: f32 = 1. / (FFT as f32 * 2.25);
        for channel in 0..2 {
            for t in 0..FRAMES {
                self.frame[BINS] = Complex32::default();
                for f in 0..BINS {
                    let k = channel * 2 * PLANE + f * FRAMES + t;
                    let bin = Complex32::new(self.spectrum[k], self.spectrum[k + PLANE]);
                    self.frame[f] = bin;
                    if f != 0 {
                        self.frame[FFT - f] = bin.conj();
                    }
                }
                self.inverse
                    .process_with_scratch(&mut self.frame, &mut self.scratch);
                for (i, bin) in self.frame.iter().enumerate() {
                    self.output[2 * (t * HOP + i) + channel] += bin.re * self.hann[i] * SCALE;
                }
            }
        }
    }

    /// An empty block flushes the last prediction. Discard padding so the
    /// resulting file stays on the original timeline, even for short clips.
    pub(super) fn push(
        &mut self,
        block: &[f32],
        mut predict: impl FnMut(&mut [f32]) -> Result<()>,
        mut write: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<()> {
        self.input.extend_from_slice(block);
        while self.input.len() >= 2 * WINDOW || (block.is_empty() && self.input.len() > 2 * MARGIN)
        {
            let valid = self.input.len();
            let count = (valid - 2 * MARGIN).min(2 * STEP);
            if self.input.len() < 2 * WINDOW {
                self.input.resize(2 * WINDOW, 0.);
            }
            self.analyze();
            predict(&mut self.spectrum)?;
            self.synthesize();
            let body = &mut self.output[2 * MARGIN..];
            for (i, (out, prev)) in body.iter_mut().zip(&self.tail).enumerate() {
                let fade = (i / 2) as f32 / BLEND as f32;
                *out = prev * (1. - fade) + *out * fade;
            }
            write(&body[..count])?;
            self.tail.clear();
            self.tail
                .extend_from_slice(&body[2 * STEP..2 * (STEP + BLEND)]);
            self.input.truncate(valid);
            self.input.drain(..count);
        }
        Ok(())
    }
}

#[test]
fn identity_prediction_keeps_stereo_timing_across_overlap_and_final_padding() -> Result<()> {
    // Impulses check both channel order and sample positions. End between
    // STEP and WINDOW to require two predictions during the final flush.
    let mut input = vec![0.; 2 * (STEP * 2 + 23)];
    let last = input.len() - 1;
    for i in [0, 2 * STEP + BLEND + 1, 4 * STEP - 10, last] {
        input[i] = 0.75;
    }
    let mut result = Vec::new();
    let mut separator = Separator::new();
    for block in input.chunks(8192).chain([&[][..]]) {
        separator.push(
            block,
            |_| Ok(()),
            |samples| {
                result.extend_from_slice(samples);
                Ok(())
            },
        )?;
    }
    assert_eq!(result.len(), input.len());
    // DC, the next two bins and Nyquist have been suppressed.
    assert!(input.iter().zip(result).all(|(a, b)| (a - b).abs() < 0.003));
    Ok(())
}
