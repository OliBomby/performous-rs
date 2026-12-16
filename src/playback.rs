//! Decoded audio and video. Audio positions count interleaved samples.
mod callback;
pub use callback::{Capture, Inputs, capture, inputs};
mod clock;
mod decoder;
mod gain_tag;
mod reader;
pub(crate) use reader::VideoReader;
use reader::{AudioReader, DecoderStop};
#[cfg(feature = "native-tests")]
mod fixtures;
#[cfg(feature = "native-tests")]
use fixtures::{audio_reader, boxed_preview_beats, chart_video, queue, video_reader};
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

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "playback")]
mod native {
    #[derive(Clone, Copy)]
    struct Track {
        index: i32,
        end: i32,
        again: i32,
        input_changed: i32,
    }
    struct ErrorDetails<'a> {
        path: &'a [u8],
        message: [u8; 64],
    }
    struct StreamInfo<'a> {
        format: &'a str,
        h264: bool,
        // A negative track index carries an FFmpeg probe failure.
        track: Track,
    }
    struct EncodedPacket {
        dts: i64,
        // A nonnegative stream index or a negative av_read_frame result.
        stream: i32,
        keyframe: bool,
    }
    #[repr(u8)]
    enum AudioOption {
        ChannelLayouts,
        InputRate,
        OutputRate,
        InputFormat,
        OutputFormat,
    }
    // A bad audio frame still carries the stream timestamp. Report the
    // layout failure after the reader has consumed that timestamp.
    enum AudioStatus {
        Ready,
        Invalid,
        MissingPlane,
    }
    // Copy only metadata. Pixel and sample buffers stay with the decoder
    // until the destination queue has accepted this frame.
    struct DecodedFrame {
        pts: i64,
        start: i64,
        numerator: i32,
        denominator: i32,
        width: i32,
        height: i32,
        input: i32,
        result: i32,
        capacity: i32,
        audio: AudioStatus,
        pixel_format: i32,
    }
    #[derive(Default)]
    struct LibraryVersions {
        built: [u32; 5],
        running: [u32; 5],
    }
    struct GainTags<'a> {
        r128: &'a [u8],
        replay: &'a [u8],
    }
    struct TempoBlock {
        samples: [f32; 768],
    }

    // SAFETY: The worker creates and drops its own tempo detector. detect
    // borrows exactly one hop and never retains the sample slice.
    unsafe extern "C++" {
        include!("tempo.hh");
        type Tempo;
        fn make_tempo(rate: u32, window: u32) -> Result<UniquePtr<Tempo>>;
        fn detect(self: Pin<&mut Tempo>, block: &mut TempoBlock) -> f32;
        fn last_beat(self: &Tempo) -> f32;
        fn beat_period(self: &Tempo) -> f32;
    }

    extern "Rust" {
        type DecoderStop;
        fn stopped(self: &DecoderStop) -> bool;
    }

    // SAFETY: Codec borrows the worker's filename and cancellation flag.
    // FFmpeg can poll the atomic flag until the codec is destroyed. The
    // adapter checks the terminator before passing it to FFmpeg. Native
    // conversion writes only to the supplied output slice and drops its
    // pointer before returning. Format names and gain metadata are borrowed
    // until the next mutation. Opening operation names are static literals.
    // Error details borrow the same filename and carry their own text.
    // The scaler checks frame geometry and format without retaining a frame.
    unsafe extern "C++" {
        include!("codec.hh");
        #[cfg(feature = "native-tests")]
        #[namespace = "logging"]
        type Level = crate::logging::ffi::Level;
        type Codec<'a>;
        fn make_codec<'a>(
            filename: &'a [u8],
            stop: &'a DecoderStop,
        ) -> Result<UniquePtr<Codec<'a>>>;
        fn library_versions(versions: &mut LibraryVersions);
        fn open_input(self: Pin<&mut Codec>) -> Result<i32>;
        fn discover_streams(self: Pin<&mut Codec>) -> Result<i32>;
        fn probe(self: Pin<&mut Codec>, video: bool) -> Result<StreamInfo<'_>>;
        fn copy_parameters(self: Pin<&mut Codec>) -> Result<i32>;
        fn gain_tags(self: &Codec) -> Result<GainTags<'_>>;
        fn activate(self: Pin<&mut Codec>, generate_pts: bool) -> Result<i32>;
        fn duration_micros(self: &Codec) -> i64;
        type Resampler;
        fn resampler(self: Pin<&mut Codec>, rate: i32) -> Result<UniquePtr<Resampler>>;
        fn set_audio_option(
            self: Pin<&mut Codec>,
            audio: Pin<&mut Resampler>,
            option: AudioOption,
        ) -> Result<i32>;
        fn seek_backward(self: Pin<&mut Codec>, timestamp: i64) -> Result<i32>;
        fn flush(self: Pin<&mut Codec>) -> Result<()>;
        fn read_packet(self: Pin<&mut Codec>) -> Result<EncodedPacket>;
        fn error_details(self: &Codec, code: i32) -> ErrorDetails<'_>;
        fn send_packet(self: Pin<&mut Codec>, drain: bool) -> Result<i32>;
        fn receive_video(self: Pin<&mut Codec>) -> Result<DecodedFrame>;
        fn receive_audio(self: Pin<&mut Codec>, audio: Pin<&mut Resampler>)
        -> Result<DecodedFrame>;
        fn configure_audio(self: Pin<&mut Codec>, audio: Pin<&mut Resampler>) -> Result<i32>;
        fn init_audio(self: Pin<&mut Codec>, audio: Pin<&mut Resampler>) -> Result<i32>;
        fn audio_capacity(self: Pin<&mut Codec>, audio: Pin<&mut Resampler>) -> Result<i32>;
        fn convert_audio(
            self: Pin<&mut Codec>,
            audio: Pin<&mut Resampler>,
            stereo: &mut [i16],
        ) -> Result<i32>;
        type VideoScaler;
        fn video_scaler(self: &Codec) -> Result<UniquePtr<VideoScaler>>;
        fn convert_video(
            self: Pin<&mut Codec>,
            scaler: Pin<&mut VideoScaler>,
            pixels: &mut [u8],
            stride: u32,
        ) -> Result<i32>;
        #[cfg(feature = "native-tests")]
        fn capture_diagnostic(self: &Codec, level: Level, message: &[u8]) -> Result<bool>;
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Poll {
        Idle,
        Preview,
        Started,
    }
    #[cfg(feature = "native-tests")]
    extern "C++" {
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        #[cxx_name = "Music"]
        type SongFiles = crate::library::ffi::Music;
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
    }
    extern "C++" {
        include!("performous-core/src/textures.rs.h");
        #[namespace = "textures"]
        type Raster = crate::textures::ffi::Raster;
    }
    struct MixKey<'a> {
        name: &'a str,
        index: usize,
    }
    // SAFETY: The native containers copy keys on insertion, return owned
    // order vectors, and never retain a reference to the song or a decoder.
    unsafe extern "C++" {
        include!("mixorder.hh");
        type SampleOrder;
        fn name_hash(name: &str) -> u64;
        #[Self = "SampleOrder"]
        fn columns(keys: &[String]) -> Result<Vec<String>>;
        fn native_order(keys: &[MixKey<'_>]) -> Result<Vec<usize>>;
        fn sample_order(current: &[String]) -> Result<UniquePtr<SampleOrder>>;
        fn insert(self: Pin<&mut SampleOrder>, name: &str) -> Result<Vec<String>>;
        fn erase(self: Pin<&mut SampleOrder>, name: &str) -> Result<()>;
    }
    #[cfg(feature = "native-tests")]
    extern "Rust" {
        #[derive(ExternType)]
        type Output;
        type AudioReader;
        type VideoReader;
        fn audio_reader(filename: &[u8], capacity: usize, rate: u32) -> Result<Box<AudioReader>>;
        fn read_music(
            files: &SongFiles,
            rate: u32,
            preview: bool,
            suppress: bool,
            fade: f64,
            start: f64,
        ) -> Result<Box<Music>>;
        fn samples(self: &AudioReader) -> &Stream;
        fn chart_video(chart: &Chart) -> Result<Box<VideoReader>>;
        fn video_reader(filename: &[u8], gap: f64) -> Result<Box<VideoReader>>;
        fn frames(self: &VideoReader) -> &Video;
        fn output() -> Box<Output>;
        type Music;
        fn music(rate: u32, preview: bool, suppress: bool, fade: f64, start: f64) -> Box<Music>;
        fn attach(self: &mut Music, name: String, reader: Box<AudioReader>);
        fn analyze_preview(self: &mut Music, preview: &Preview, rate: u32);
        fn play_music(self: &Output, song: Box<Music>);
        fn fade_to_silence(self: &Output, fade: f64, suppress: bool) -> Result<()>;
        fn render_block(self: &Output, output: &mut [f32], rate: f64);
        type Queue;
        fn queue() -> Box<Queue>;
        fn enqueue(self: &mut Queue, output: &Output, song: Box<Music>);
        fn poll(self: &mut Queue, output: &Output, analyze: bool) -> Poll;
        fn preview_pcm(self: &Queue) -> Vec<f32>;
        fn duration(self: &Output) -> f64;
        fn playing(self: &Output) -> bool;
        fn pause(self: &Output, state: bool);
        fn paused(self: &Output) -> bool;
        fn load_sample(self: &Output, name: String, reader: Box<AudioReader>, order: Vec<String>);
        fn remove_sample(self: &Output, name: &str);

        type Preview;
        #[rust_name = "boxed_preview_beats"]
        fn preview_beats(start: f64, has_beats: bool) -> Box<Preview>;
        fn take_beats(self: &Preview) -> Vec<f64>;

        type Video;
        fn take(self: &Video, time: f64) -> Raster;

        type Stream;
        fn preview(self: &Stream, output: &mut [f32], volume: f32);
    }
}
pub mod ffi {
    pub use super::native::*;
    #[cfg(not(feature = "native-tests"))]
    pub use crate::library::ffi::{Chart, Music as SongFiles};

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
use ffi::{Action, Guide, Request};

// One flag per 4 KiB of interleaved audio. A seek invalidates all samples,
// but the callback should never have to clear several seconds of music.
const PAGE_SAMPLES: usize = 2048;

struct Buffer {
    data: Box<[i16]>,
    stale: Box<[bool]>,
    stale_pages: usize,
    write: i64,
    read: i64,
    eof: Option<i64>,
    format_changed: bool,
    seek: bool,
    quit: bool,
}

impl Buffer {
    fn invalidate(&mut self) {
        self.stale.fill(true);
        self.stale_pages = self.stale.len();
    }

    // Only the first access after a seek needs to initialize a page.
    // Both ends of a wrapped block may fall on the same page.
    fn initialize(&mut self, start: usize, len: usize) {
        if self.stale_pages == 0 || len == 0 {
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
            if std::mem::take(&mut self.stale[page]) {
                let base = page * PAGE_SAMPLES;
                let limit = (base + PAGE_SAMPLES).min(self.data.len());
                self.data[base..limit].fill(0);
                self.stale_pages -= 1;
            }
        }
    }

    // The preview snapshot needs silence even in areas the decoder has
    // not reached. Write it directly to the snapshot without paging in
    // or modifying the rest of the live ring.
    fn snapshot(&self, out: &mut [i16]) {
        if self.stale_pages == 0 {
            out.copy_from_slice(&self.data[..out.len()]);
            return;
        }
        for (page, dest) in out.chunks_mut(PAGE_SAMPLES).enumerate() {
            if self.stale[page] {
                dest.fill(0);
            } else {
                let base = page * PAGE_SAMPLES;
                dest.copy_from_slice(&self.data[base..base + dest.len()]);
            }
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
                stale: vec![false; capacity.div_ceil(PAGE_SAMPLES)].into_boxed_slice(),
                stale_pages: 0,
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
        if !self.read(&mut [], position, 1.0) {
            return true;
        }
        let b = self.lock();
        let buffered = b.write - b.read;
        let size = b.data.len() as i64;
        // A short clip (or a preview close to the end of a song) can never
        // reach the normal watermark once the decoder is waiting at EOF.
        (buffered > size / 16 && buffered <= size) || (!b.seek && b.eof.is_some())
    }

    pub fn read(&self, output: &mut [f32], position: i64, volume: f32) -> bool {
        self.read_block::<false>(output, position, volume, 1.)
            .is_some()
    }

    // A single steady stem or an effect can contribute directly without
    // building a separate zeroed mix for the final volume adjustment.
    fn mix_direct(&self, output: &mut [f32], position: i64, level: f32, volume: f32) -> bool {
        debug_assert!(position >= 0);
        let mixed = self.read_block::<true>(output, position, level, volume);
        // A seek or the last partial block contributed a buffer of zeros.
        for value in &mut output[mixed.unwrap_or(0)..] {
            *value += 0.;
        }
        mixed.is_some()
    }

    fn read_block<const DIRECT: bool>(
        &self,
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
        let mut b = self.lock();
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
            let start = (b.read % size as i64) as usize;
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
        let wake = b.consume_to(next);
        drop(b);
        if wake {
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
        let mut snapshot = vec![1; n];
        s.lock().snapshot(&mut snapshot);
        assert_eq!(&snapshot[n - 2..], &[12000, 3000]);
        assert_eq!(snapshot[0], -9000);
        assert!(snapshot[1..n - 2].iter().all(|&x| x == 0));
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
