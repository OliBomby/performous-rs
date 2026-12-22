//! Decoded audio and video.
//!
//! The transport exposes song time in seconds. Stream positions count
//! interleaved samples, so one stereo frame advances the position by two.
//! Decoder threads fill one ring buffer per stem. If a decoder holds its
//! buffer during a mix, that stem skips a block and rejoins at the current
//! song position. The other stems keep playing.
mod camera;

pub(crate) use camera::CameraFeed;
mod callback;
pub use callback::{Capture, Inputs, capture, inputs};
mod clock;
mod decoder;
mod gain_tag;
mod reader;
use reader::AudioReader;
pub(crate) use reader::DecoderStop;
pub(crate) use reader::VideoReader;

mod mixer;

mod order;

mod output;
pub(crate) use order::{Effects, microphone_columns};
mod preview;
mod queue;
mod singers;
mod startup;
mod stems;
mod tempo;
use queue::{Music, Queue, music};
pub(crate) use singers::{MAX_ANALYZERS, mic_color, mic_names};
pub use singers::{Singers, singers};
pub(crate) use stems::read_music;
pub(crate) const MIX_RATE: u32 = 48_000;
mod video;
use crate::vocals::note_to_frequency;
pub use clock::{AudioClock, audio_clock};
pub use decoder::{
    Gain, GainSource, Timeline, TimestampMode, gain, seek_timestamp, timeline, timestamp_mode,
};
pub use mixer::{Effect, Mixer, Transport, effect, mixer, transport};
pub use output::{Output, Ticket, output};
pub use preview::{Preview, preview_beats};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
pub use video::{Video, rgb_frame, video_queue};

pub mod types {
    #[derive(Clone, Copy)]
    pub struct Track {
        pub index: i32,
        pub end: i32,
        pub again: i32,
        pub input_changed: i32,
    }
    #[derive(Default)]
    pub struct CameraMode {
        pub width: i32,
        pub height: i32,
        pub fps: f64,
        pub record: bool,
    }

    pub struct ErrorDetails<'a> {
        pub path: &'a [u8],
        pub message: [u8; 64],
    }

    pub struct StreamInfo<'a> {
        pub format: &'a str,
        pub h264: bool,
        // A negative track index carries an FFmpeg probe failure.
        pub track: Track,
    }

    pub struct EncodedPacket {
        pub dts: i64,
        // A nonnegative stream index or a negative av_read_frame result.
        pub stream: i32,
        pub keyframe: bool,
    }
    #[repr(u8)]
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum AudioOption {
        InputLayout,
        OutputLayout,
        InputRate,
        OutputRate,
        InputFormat,
        OutputFormat,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum AudioStatus {
        Ready,
        Invalid,
        MissingPlane,
    }

    pub struct DecodedFrame {
        pub pts: i64,
        pub start: i64,
        pub numerator: i32,
        pub denominator: i32,
        pub width: i32,
        pub height: i32,
        pub input: i32,
        pub result: i32,
        pub capacity: i32,
        pub audio: AudioStatus,
        pub pixel_format: i32,
    }
    #[derive(Default)]
    pub struct LibraryVersions {
        pub built: [u32; 5],
        pub running: [u32; 5],
    }

    pub struct GainTags<'a> {
        pub r128: &'a [u8],
        pub replay: &'a [u8],
    }
    pub use crate::library::types::{Chart, Music as SongFiles};

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Action {
        Decode,
        Seek,
        Stop,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Preparation {
        Waiting,
        Ready,
        Analyze,
    }
    pub struct Request {
        pub action: Action,
        pub seconds: f64,
    }
    pub struct Guide {
        pub begin: f64,
        pub end: f64,
        pub note: f32,
        pub sleep: bool,
    }
}
use types::{Action, Guide, Request};

// One flag per 4 KiB of interleaved audio. A seek invalidates all samples,
// but the callback should never have to clear several seconds of music.
const PAGE_SAMPLES: usize = 2048;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Zero,
    Live,
    Stale,
}

struct Buffer {
    data: Box<[i16]>,
    pages: Box<[Page]>,
    silent_pages: usize,
    write: i64,
    read: i64,
    eof: Option<i64>,
    format_changed: bool,
    seek: bool,
    quit: bool,
}

impl Buffer {
    fn invalidate(&mut self) {
        self.pages.fill(Page::Stale);
        self.silent_pages = self.pages.len();
    }

    // Only the first access after a seek needs to initialize a page.
    // Both ends of a wrapped block may fall on the same page.
    fn initialize(&mut self, start: usize, len: usize) {
        if self.silent_pages == 0 || len == 0 {
            return;
        }
        let first = len.min(self.data.len() - start);
        self.clear_pages(start, start + first);
        if first < len {
            self.clear_pages(0, len - first);
        }
    }

    fn clear_pages(&mut self, start: usize, end: usize) {
        for page in start / PAGE_SAMPLES..end.div_ceil(PAGE_SAMPLES) {
            match std::mem::replace(&mut self.pages[page], Page::Live) {
                Page::Live => continue,
                Page::Zero => (),
                Page::Stale => {
                    let base = page * PAGE_SAMPLES;
                    let limit = (base + PAGE_SAMPLES).min(self.data.len());
                    self.data[base..limit].fill(0);
                }
            }
            self.silent_pages -= 1;
        }
    }

    fn writer_blocked(&self) -> bool {
        !self.quit
            && !self.seek
            && self.write >= self.read.saturating_add((self.data.len() / 2) as i64)
    }

    /// The decoder sleeps at half capacity or at EOF. A normal read can only
    /// let a producer continue by crossing below the half-capacity threshold.
    fn consume_to(&mut self, position: i64) -> bool {
        let blocked = self.writer_blocked();
        self.read = position;
        self.seek || (blocked && !self.writer_blocked())
    }
}

struct Shared {
    state: Mutex<Buffer>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct Stream {
    shared: Arc<Shared>,
    rate: u32,
    container_duration: f64,
    duration: Arc<AtomicU64>,
    gain: f32,
}

pub fn stream(capacity: usize, rate: u32) -> Stream {
    Stream {
        shared: Arc::new(Shared {
            state: Mutex::new(Buffer {
                data: vec![0; capacity].into_boxed_slice(),
                pages: vec![Page::Zero; capacity.div_ceil(PAGE_SAMPLES)].into_boxed_slice(),
                silent_pages: capacity.div_ceil(PAGE_SAMPLES),
                write: 0,
                read: 0,
                eof: None,
                format_changed: false,
                seek: false,
                quit: false,
            }),
            changed: Condvar::new(),
        }),
        rate,
        container_duration: f64::INFINITY,
        duration: Arc::new(AtomicU64::new(f64::INFINITY.to_bits())),
        gain: 1.0,
    }
}

fn sample(value: i16) -> f32 {
    crate::audio::sample::Pcm::S16.decode(i32::from(value))
}

// Match the blocking readers' poison recovery without making the callback wait.
fn try_lock<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    use std::sync::TryLockError;
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

impl Stream {
    fn samples_per_second(&self) -> f64 {
        f64::from(self.rate) * 2.0
    }

    pub fn configure(&mut self, duration: f64, gain: f32) {
        self.container_duration = duration;
        self.duration.store(duration.to_bits(), Ordering::Relaxed);
        self.gain = gain;
    }

    /// A file containing different sample rates can outlast the demuxer's
    /// estimate. Keep the original duration for uninterrupted formats.
    pub fn format_changed(&self) {
        self.lock().format_changed = true;
    }

    fn duration(&self) -> f64 {
        f64::from_bits(self.duration.load(Ordering::Relaxed))
    }

    fn lock(&self) -> MutexGuard<'_, Buffer> {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stop(&self) {
        self.lock().quit = true;
        self.shared.changed.notify_all();
    }

    /// The decoder sleeps at EOF until playback requests a seek or shutdown.
    pub fn request(&self, eof: bool) -> Request {
        let mut b = self.lock();
        if eof {
            b.eof = Some(b.write);
            b = self
                .shared
                .changed
                .wait_while(b, |b| !b.quit && !b.seek)
                .unwrap_or_else(|e| e.into_inner());
        }
        let action = if b.quit {
            Action::Stop
        } else if b.seek {
            b.seek = false;
            b.eof = None;
            b.write = b.read;
            Action::Seek
        } else {
            Action::Decode
        };
        Request {
            action,
            seconds: b.read as f64 / self.samples_per_second(),
        }
    }

    /// Report an unexpected position for the host's gap log. Drop obsolete
    /// frames if a consumer has moved on while the decoder was asleep.
    pub fn write(&self, samples: &[i16], position: i64) -> i64 {
        let b = self.lock();
        let size = b.data.len();
        if position < b.read || size == 0 {
            return position;
        }
        let mut b = self
            .shared
            .changed
            .wait_while(b, |b| b.writer_blocked())
            .unwrap_or_else(|e| e.into_inner());
        if b.quit || b.seek || position < b.read {
            return position;
        }
        let expected = b.write;
        let mut offset = (position % size as i64) as usize;
        b.initialize(offset, samples.len().min(size));
        // A decoded frame can be larger than the ring. Never copy past a wrap.
        for chunk in samples.chunks(size) {
            let first = chunk.len().min(size - offset);
            b.data[offset..offset + first].copy_from_slice(&chunk[..first]);
            b.data[..chunk.len() - first].copy_from_slice(&chunk[first..]);
            offset = (offset + chunk.len()) % size;
        }
        b.write = position.saturating_add(samples.len() as i64);
        if b.format_changed {
            let decoded = b.write as f64 / self.samples_per_second();
            if decoded.is_finite() && decoded > self.duration() {
                self.duration.store(decoded.to_bits(), Ordering::Relaxed);
            }
        }
        expected
    }

    pub fn prepare(&self, position: i64) -> bool {
        let Some(mut b) = try_lock(&self.shared.state) else {
            return false;
        };
        if self
            .read_block::<false>(&mut b, &mut [], position, 1., 1.)
            .is_none()
        {
            return true;
        }
        let buffered = b.write - b.read;
        let size = b.data.len() as i64;
        // A short clip (or a preview close to the end of a song) can never
        // reach the normal watermark once the decoder is waiting at EOF.
        (buffered > size / 16 && buffered <= size) || (!b.seek && b.eof.is_some())
    }

    /// Synchronous read for callers outside the audio callback.
    pub fn read(&self, output: &mut [f32], position: i64, volume: f32) -> bool {
        self.read_block::<false>(&mut self.lock(), output, position, volume, 1.)
            .is_some()
    }

    // A busy decoder contributes silence for this block. Only EOF retires
    // the track. The transport keeps time across all stems.
    fn try_mix<const DIRECT: bool>(
        &self,
        output: &mut [f32],
        position: i64,
        level: f32,
        volume: f32,
    ) -> bool {
        let Some(mut b) = try_lock(&self.shared.state) else {
            return true;
        };
        let mixed = self.read_block::<DIRECT>(&mut b, output, position, level, volume);
        drop(b);
        if DIRECT {
            // Preserve the sign of zero from the two-pass mix.
            for value in &mut output[mixed.unwrap_or(0)..] {
                *value += 0.;
            }
        }
        mixed.is_some()
    }

    fn read_block<const DIRECT: bool>(
        &self,
        b: &mut Buffer,
        output: &mut [f32],
        position: i64,
        level: f32,
        volume: f32,
    ) -> Option<usize> {
        let mut count = output.len();
        if position < 0 {
            let skipped = position.unsigned_abs().min(count as u64) as usize;
            output[..skipped].fill(0.0);
            count -= skipped;
            if count == 0 {
                return Some(0);
            }
            // The original mixes a block crossing zero at offset zero.
        }
        let pos = position.max(0);
        let end = pos.checked_add(count as i64)?;
        if b.quit
            || b.eof.is_some_and(|p| end >= p)
            || end as f64 / self.samples_per_second() >= self.duration()
        {
            return None;
        }
        let size = b.data.len();
        if size == 0 {
            return None;
        }
        count = count.min(size);
        let next = pos + count as i64;
        let output = &mut output[..count];
        if pos < b.read || pos - b.read >= (size - count) as i64 {
            if DIRECT {
                count = 0;
            } else {
                output.fill(0.0);
            }
            b.seek = true;
            b.invalidate();
        } else {
            // After a skipped block the playhead is ahead of the last read.
            let start = (pos % size as i64) as usize;
            b.initialize(start, count);
            let (before, after) = b.data.split_at(start);
            let gain = level * self.gain;
            let mix = |dest: &mut f32, src: &i16| {
                *dest += if DIRECT {
                    // Preserve both roundings and the sign of a silent sample
                    // from the original zeroed intermediate mix.
                    (0.0 + gain * sample(*src)) * volume
                } else {
                    gain * sample(*src)
                };
            };
            let (first, rest) = output.split_at_mut(count.min(after.len()));
            for (dest, src) in first.iter_mut().zip(after) {
                mix(dest, src);
            }
            for (dest, src) in rest.iter_mut().zip(before) {
                mix(dest, src);
            }
        }
        if b.consume_to(next) {
            self.shared.changed.notify_all();
        }
        Some(count)
    }

    pub fn preview(&self, output: &mut [f32], volume: f32) {
        let mut b = self.lock();
        let count = b.data.len().min(output.len().saturating_mul(2));
        b.initialize(0, count);
        tempo::downmix(&b.data, output, volume);
    }
}

pub fn fade(
    output: &mut [f32],
    samples: &[f32],
    level: &mut f64,
    rate: &mut f64,
    volume: f32,
    suppress: bool,
) -> bool {
    if *level == 1.0 && *rate == 0.0 {
        // The product of two finite f32 values fits exactly in f64. With
        // unity fade, both paths round just once before adding the sample.
        add(output, samples, volume);
    } else {
        // Advance the gain once per stereo pair, including a final
        // unpaired left sample if either buffer ends mid-frame.
        let count = output.len().min(samples.len());
        let (frames, tail) = output[..count].as_chunks_mut::<2>();
        let (stereo, end) = samples[..count].as_chunks::<2>();
        let mut mix_frame = |out: &mut [f32], input: &[f32]| {
            *level += *rate;
            if *level <= 0. {
                return false;
            }
            if *level > 1. {
                *level = 1.;
                *rate = 0.;
            }
            for (dest, src) in out.iter_mut().zip(input) {
                *dest += (f64::from(*src) * *level * f64::from(volume)) as f32;
            }
            true
        };
        for (out, input) in frames.iter_mut().zip(stereo) {
            if !mix_frame(out, input) {
                return false;
            }
        }
        if !tail.is_empty() && !mix_frame(tail, end) {
            return false;
        }
    }
    if suppress {
        suppress_center(output);
    }
    true
}

fn suppress_center(output: &mut [f32]) {
    for [left, right] in output.as_chunks_mut::<2>().0 {
        *left -= *right;
        *right = *left;
    }
}

pub fn add(output: &mut [f32], samples: &[f32], volume: f32) {
    for (dest, src) in output.iter_mut().zip(samples) {
        *dest += src * volume;
    }
}

pub fn synth(output: &mut [f32], notes: &[Guide], position: f64, phase: &mut f64, rate: f64) {
    if output.is_empty() {
        return;
    }
    for s in output.iter_mut() {
        *s *= 0.3;
    }
    let Some(n) = notes
        .iter()
        .find(|n| n.end >= position || n.end.is_nan() || position.is_nan())
    else {
        *phase = 0.0;
        return;
    };
    if n.sleep || n.begin > position {
        *phase = 0.0;
        return;
    }
    let note = f64::from(n.note % 12.0);
    let d = (note + 1.0) / 13.0;
    let freq = note_to_frequency(note + 48.0, 440.0);
    let increment = std::f64::consts::TAU * freq / rate;
    for frame in output.chunks_mut(2) {
        let value = d * 0.2 * phase.sin()
            + 0.2 * (2.0 * *phase).sin()
            + (1.0 - d) * 0.2 * (4.0 * *phase).sin();
        *phase += increment;
        for s in frame {
            *s += value as f32;
        }
    }
}

#[cfg(test)]
mod buffer_tests {
    use super::*;
    #[test]
    fn seeks_invalidate_samples_without_clearing_distant_pages_in_the_callback() {
        let n = 8194;
        let s = stream(n, 48000);
        s.write(&vec![32000; n], 0);
        let mut out = [1.; 4];
        assert!(s.read(&mut out, n as i64 * 2 - 6, 1.));
        assert_eq!(out, [0.; 4]);
        assert_eq!(s.lock().data[4096], 32000);
        assert_eq!(s.request(false).action, Action::Seek);
        s.write(&[12000, 3000, -9000], n as i64 * 2 - 2);
        assert_eq!(s.lock().data[4096], 32000);
        assert!(s.read(&mut out, n as i64 * 2 - 2, 1.));
        assert_eq!(out, [12000., 3000., -9000., 0.].map(|x| x / 32767.));
        out.fill(0.);
        s.read(&mut [], n as i64 * 2 + 4096, 1.);
        assert!(s.read(&mut out, n as i64 * 2 + 4096, 1.));
        assert_eq!(out, [0.; 4]);
    }

    #[test]
    fn ordinary_reads_only_signal_when_a_writer_can_continue() {
        let stream = stream(16, 8);
        let mut b = stream.lock();
        b.write = 12;
        assert!(!b.consume_to(4));
        assert!(b.consume_to(5));
        assert!(!b.consume_to(6));
        b.eof = Some(12);
        assert!(!b.consume_to(7));
        b.seek = true;
        assert!(b.consume_to(0));
    }
}
