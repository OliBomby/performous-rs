//! FFmpeg time bases, seek decisions and per-stream loudness normalization.
use std::collections::VecDeque;

#[derive(Debug)]
pub struct Timeline {
    pub position: f64,
    pub frames: i64,
    waiting: bool,
    pub(super) errors: u8,
    avi_ticks: VecDeque<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum GainSource {
    NoneFound,
    R128,
    Replay,
}

#[derive(Debug)]
pub struct Gain {
    pub source: GainSource,
    pub db: f64,
    pub factor: f64,
}

pub(super) fn track_gain(gain: Gain) -> Option<f32> {
    use crate::logging::{
        record,
        types::{Level, System},
    };
    let log = |message: &str| record(System::Ffmpeg, Level::Debug, message.as_bytes());
    if gain.source != GainSource::R128 {
        log("No R128 Audio Gain in file");
    }
    let source = match gain.source {
        GainSource::R128 => "R128",
        GainSource::Replay => "REPLAY",
        GainSource::NoneFound => {
            log("No REPLAY Audio Gain in file");
            return None;
        }
    };
    log(&format!(
        "{source} Audio Gain is [{:.2}] dB, Linear Gain is [{:.2}]",
        gain.db, gain.factor
    ));
    Some(gain.factor as f32)
}

// Only the video stream needs a container-specific packet clock. Audio
// continues counting resampled stereo frames even in the same container.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum TimestampMode {
    Normal,
    AviH264,
    Transport,
}

pub fn timestamp_mode(format: &str, video: bool, h264: bool) -> TimestampMode {
    match (format, video, h264) {
        ("avi", true, true) => TimestampMode::AviH264,
        ("mpegts", true, _) => TimestampMode::Transport,
        _ => TimestampMode::Normal,
    }
}

/// Read the original gain and peak before playback applies peak limiting.
pub(super) fn replay_values(replay: &[u8]) -> (Option<f64>, f64) {
    // FFmpeg uses INT32_MIN when only album gain is available.
    let db = replay
        .first_chunk()
        .map(|bytes| i32::from_ne_bytes(*bytes))
        .filter(|&track| track != i32::MIN)
        .map(|track| f64::from(track) / 100_000.);
    // AVReplayGain stores the unsigned track peak after track gain.
    // 100000 is full scale. A missing or zero peak means unknown.
    let peak = replay
        .get(4..)
        .and_then(|tail| tail.first_chunk())
        .map_or(0., |bytes| f64::from(u32::from_ne_bytes(*bytes)) / 100_000.);
    (db, peak)
}

/// R128 metadata is a signed Q7.8 value and takes priority over ReplayGain.
pub fn gain(r128: f64, replay: &[u8]) -> Gain {
    let (db, peak) = replay_values(replay);
    if r128.is_normal() {
        limited_gain(GainSource::R128, r128 / 256.0 + 5.0, peak)
    } else if let Some(db) = db {
        limited_gain(GainSource::Replay, db, peak)
    } else {
        Gain::default()
    }
}

impl super::types::GainTags<'_> {
    pub(super) fn gain(&self) -> Gain {
        let native = gain(super::gain_tag::r128(self.r128), self.replay);
        // FFmpeg exposes ReplayGain as text only for some containers (e.g. Opus).
        let number = |bytes| {
            std::str::from_utf8(bytes)
                .ok()?
                .split_whitespace()
                .next()?
                .parse::<f64>()
                .ok()
        };
        let peak = number(self.track_peak).unwrap_or_default();
        if native.source == GainSource::NoneFound {
            return number(self.track_gain).map_or_else(Gain::default, |db| {
                limited_gain(GainSource::Replay, db, peak)
            });
        }
        if peak.is_finite() && native.factor * peak > 1. {
            return limited_gain(native.source, native.db, peak);
        }
        native
    }
}

pub(super) fn limited_gain(source: GainSource, db: f64, peak: f64) -> Gain {
    let factor = 10.0_f64.powf(db / 20.);
    if !(factor as f32).is_normal() {
        return Gain::default();
    }
    if peak.is_finite() && factor * peak > 1. {
        let factor = peak.recip();
        return Gain {
            source,
            db: 20. * factor.log10(),
            factor,
        };
    }
    Gain { source, db, factor }
}

impl Default for Gain {
    fn default() -> Self {
        Self {
            source: GainSource::NoneFound,
            db: 0.,
            factor: 1.,
        }
    }
}

pub fn timeline() -> Timeline {
    Timeline {
        position: 0.,
        frames: -1,
        waiting: false,
        errors: 0,
        avi_ticks: VecDeque::new(),
    }
}

pub(super) const MICROS_PER_SECOND: f64 = 1_000_000.0;

// Keep FFmpeg's av_q2d operation order, including for non-unit numerators.
pub(super) fn seconds_per_tick(numerator: i32, denominator: i32) -> f64 {
    f64::from(numerator) / f64::from(denominator)
}

#[test]
fn frame_time_base_keeps_the_native_ratio_before_multiplication() {
    for (num, den, expected) in [
        (1, 44_100, 1.0 / 44_100.0_f64),
        (1001, 30_000, 1001. / 30_000.),
        (1, 90_000, 1. / 90_000.),
    ] {
        let scale = seconds_per_tick(num, den);
        assert_eq!(scale.to_bits(), expected.to_bits());
        let mut clock = timeline();
        clock.timestamp(12_456_789, 12_450_001, scale);
        let reference = 12_456_789.0 * expected - 12_450_001.0 * expected;
        assert_eq!(clock.position.to_bits(), reference.to_bits());
    }
}

pub fn seek_timestamp(seconds: f64) -> Result<i64, &'static str> {
    let timestamp = seconds * MICROS_PER_SECOND;
    if !timestamp.is_finite() || timestamp.abs() >= 9223372036854775808.0 {
        return Err("Invalid seek position");
    }
    Ok(timestamp as i64)
}

impl Timeline {
    pub fn after_seek(&mut self, mode: TimestampMode) {
        self.frames = -1;
        self.avi_ticks.clear();
        // Transport streams can land on predictive pictures after a backward seek.
        self.waiting = mode == TimestampMode::Transport;
    }
    pub fn accept_packet(&mut self, keyframe: bool) -> bool {
        self.waiting &= !keyframe;
        !self.waiting
    }

    pub(crate) fn has_audio(&self) -> bool {
        self.frames >= 0
    }

    // AVI supplies frame slots in order, even when H.264 stores the pictures
    // out of order. Match those slots to decoder output in presentation order.
    pub fn avi_packet(&mut self, dts: i64) {
        // Bound memory for damaged streams that never produce a picture.
        if self.avi_ticks.len() == 256 {
            self.avi_ticks.pop_front();
        }
        self.avi_ticks.push_back(dts);
    }

    pub(super) fn pending_avi(&self) -> bool {
        !self.avi_ticks.is_empty()
    }

    pub fn timestamp(&mut self, pts: i64, start_time: i64, time_base: f64) {
        let slot = self.avi_ticks.pop_front();
        let pts = if pts == i64::MIN {
            slot.unwrap_or(pts)
        } else {
            pts
        };
        if pts != i64::MIN {
            self.position = pts as f64 * time_base;
            // Keep the two rounded products separate, as in the original player.
            if start_time != i64::MIN {
                self.position -= start_time as f64 * time_base;
            }
        }
    }

    /// Return the interleaved stereo sample index of the converted block.
    /// Decoded sample counts and resampled frame counts use different rates.
    pub fn audio_block(
        &mut self,
        rate: i32,
        input: i32,
        output: i32,
        time_base: f64,
    ) -> Result<i64, &'static str> {
        if rate <= 0 || input < 0 || output < 0 {
            return Err("Invalid decoded audio block");
        }
        let frames = if self.frames == -1 {
            let at = self.position * f64::from(rate) + 0.5;
            if !at.is_finite() || at.abs() >= 4611686018427387904.0 {
                return Err("Invalid decoded audio timestamp");
            }
            at as i64
        } else {
            self.frames
        };
        let next = frames
            .checked_add(i64::from(output))
            .ok_or("Audio timestamp overflow")?;
        if next > i64::MAX / 2 {
            return Err("Audio timestamp overflow");
        }
        let index = frames.checked_mul(2).ok_or("Audio timestamp overflow")?;
        self.frames = next;
        self.position += f64::from(input) * time_base;
        Ok(index)
    }

    pub fn failed(&mut self, seeking: bool) -> bool {
        self.errors = self.errors.saturating_add(1);
        if seeking || self.errors >= 3 {
            self.errors = 0;
            return true;
        }
        false
    }
}
