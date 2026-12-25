//! Decode the untagged stems in lockstep. Only keep one block plus the
//! remainder of the last packet per stem, even for long concerts.
use super::*;
use crate::playback::MIX_RATE;
use ebur128::{EbuR128, Mode};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;

struct Pending {
    samples: RefCell<VecDeque<i16>>,
    rate: i32,
}

impl AudioTarget for Pending {
    fn publish_pcm(
        &self,
        time: &mut Timeline,
        frame: &AudioFrame,
        samples: &[i16],
    ) -> Result<Option<AudioIssue>, &'static str> {
        let at = time.audio_block(
            self.rate,
            frame.input,
            (samples.len() / 2) as i32,
            frame.time_base,
        )?;
        if at >= 0 {
            self.samples.borrow_mut().extend(samples);
        }
        Ok(None)
    }
}

struct Stem<'a> {
    codec: Codec<'a>,
    conversion: AudioConversion,
    time: Timeline,
    pending: Pending,
    eof: bool,
}

impl<'a> Stem<'a> {
    fn open(path: &'a CStr, stop: &'a DecoderStop, rate: u32) -> io::Result<Self> {
        let mut codec = make_codec(path, stop);
        let info = codec.open_audio(rate as i32)?;
        Ok(Self {
            codec,
            conversion: info.into(),
            time: timeline(),
            pending: Pending {
                samples: RefCell::default(),
                rate: rate as i32,
            },
            eof: false,
        })
    }

    fn mix(&mut self, block: &mut [f32], stop: &DecoderStop) -> DecodeResult<usize> {
        while !self.eof && self.pending.samples.get_mut().len() < block.len() {
            if stop.stopped() {
                return Err(io::Error::from(io::ErrorKind::Interrupted).into());
            }
            self.eof = decode(
                &mut self.codec,
                self.conversion.track,
                &self.pending,
                &mut self.time,
                TimestampMode::Normal,
                stop,
                &mut self.conversion,
            )? == Status::End;
        }
        let pending = self.pending.samples.get_mut();
        let count = block.len().min(pending.len());
        for (out, sample) in block.iter_mut().zip(pending.drain(..count)) {
            *out += crate::playback::sample(sample);
        }
        Ok(count)
    }
}

/// Decode stereo blocks without applying playback gain or buffering the song.
pub(in crate::playback) fn read_blocks(
    file: &Path,
    stop: &DecoderStop,
    rate: u32,
    frames: usize,
    mut consume: impl FnMut(&[f32]) -> DecodeResult<()>,
) -> DecodeResult<()> {
    let path = media_path(file.as_os_str().as_encoded_bytes())?;
    let mut stem = Stem::open(&path, stop, rate)?;
    let mut block = vec![0.; frames * 2];
    loop {
        block.fill(0.);
        let count = stem.mix(&mut block, stop)?;
        if count == 0 {
            return Ok(());
        }
        consume(&block[..count])?;
    }
}

pub(in crate::playback) fn measure<'a>(
    files: impl Iterator<Item = &'a Path>,
    stop: &DecoderStop,
) -> DecodeResult<(f64, f64)> {
    let paths = files
        .map(|file| media_path(file.as_os_str().as_encoded_bytes()))
        .collect::<io::Result<Vec<_>>>()?;
    let mut stems = paths
        .iter()
        .map(|path| Stem::open(path, stop, MIX_RATE))
        .collect::<io::Result<Vec<_>>>()?;
    let mut meter = EbuR128::new(2, MIX_RATE, Mode::I | Mode::HISTOGRAM | Mode::SAMPLE_PEAK)?;
    let mut block = vec![0.; MIX_RATE as usize / 5];
    loop {
        block.fill(0.);
        let mut count = 0;
        for stem in &mut stems {
            count = count.max(stem.mix(&mut block, stop)?);
        }
        if count == 0 {
            break;
        }
        meter.add_frames_f32(&block[..count])?;
    }
    measured_gain(&meter)
}

fn measured_gain(meter: &EbuR128) -> DecodeResult<(f64, f64)> {
    let loudness = meter.loudness_global()?;
    let peak = meter.sample_peak(0)?.max(meter.sample_peak(1)?);
    if !loudness.is_finite() || peak <= 0. {
        // Silence and clips shorter than one gating block have no integrated level.
        return Ok((0., peak));
    }
    // ReplayGain 2.0 reference, consistent with the +5 dB R128 tag adjustment.
    Ok((-18. - loudness, peak))
}

#[test]
fn silence_and_short_clips_do_not_get_boosted() {
    for block in [vec![0.; 96000], vec![0.4; 9600]] {
        let mut meter =
            EbuR128::new(2, MIX_RATE, Mode::I | Mode::HISTOGRAM | Mode::SAMPLE_PEAK).unwrap();
        meter.add_frames_f32(&block).unwrap();
        assert_eq!(measured_gain(&meter).unwrap().0, 0.);
    }
}
