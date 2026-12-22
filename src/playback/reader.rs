//! Own the decoder until it finishes. Queue shutdown must wake blocked
//! producers before joining them, including readers waiting at EOF.
use super::{
    Stream, Timeline, TimestampMode, Video, seek_timestamp, stream, timeline,
    types::{Action, AudioStatus, DecodedFrame, EncodedPacket, Request, Track},
    video::Picture,
    video_queue,
};
use crate::av::{Decoder as Codec, Resampler, VideoScaler};
use crate::library::types::Chart;
use crate::logging::{
    record_message,
    types::{Level, System},
};
use crate::textures::types::Raster;
use std::ffi::{CStr, CString};
use std::io;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};

mod analysis;
pub(super) use analysis::measure;

type DecodeResult<T = Status> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq, Eq)]
enum Status {
    Ready,
    Again,
    End,
}

#[derive(Debug, PartialEq, Eq)]
enum Packet {
    Skip,
    Send(i64),
    End,
}

impl Track {
    fn packet(self, read: EncodedPacket, time: &mut Timeline) -> Result<Packet, i32> {
        // Demux errors (including EAGAIN) are read failures. Only the
        // codec's send/receive pair uses EAGAIN for flow control.
        if read.stream == self.end {
            return Ok(Packet::End);
        }
        if read.stream < 0 {
            return Err(read.stream);
        }
        // A keyframe on another stream cannot resume a transport seek.
        Ok(
            if read.stream == self.index && time.accept_packet(read.keyframe) {
                Packet::Send(read.dts)
            } else {
                Packet::Skip
            },
        )
    }

    // The first EAGAIN asks us to drain the codec. A retry must succeed,
    // even if the driver returns EAGAIN or EOF for that second submission.
    fn status(self, code: i32, retry: bool) -> Result<Status, i32> {
        match code {
            0.. => Ok(Status::Ready),
            _ if !retry && code == self.again => Ok(Status::Again),
            _ if !retry && code == self.end => Ok(Status::End),
            _ => Err(code),
        }
    }

    fn check(self, codec: &Codec, code: i32, retry: bool, operation: &str) -> DecodeResult {
        self.status(code, retry)
            .map_err(|error| codec.failure(error, operation))
    }
}

impl Codec<'_> {
    fn seek(&mut self, seconds: f64, video: bool) -> DecodeResult<()> {
        let code = self.seek_backward(seek_timestamp(seconds)?)?;
        if code < 0 {
            return Err(self.failure(code, "av_seek_frame"));
        }
        if video {
            self.flush()?;
        }
        Ok(())
    }

    fn reconfigure_audio(&mut self, audio: &mut Resampler) -> DecodeResult<()> {
        let code = self.configure_audio(audio)?;
        if code < 0 {
            return Err(self.failure(code, "swr_config_frame"));
        }
        let code = self.init_audio(audio)?;
        if code < 0 {
            return Err(self.failure(code, "swr_init"));
        }
        Ok(())
    }

    #[cold]
    fn diagnostic(&self, level: Level, message: Vec<u8>) -> DecodeResult<()> {
        record_message(System::FFMPEG, level, message);
        Ok(())
    }

    #[cold]
    fn failure(&self, code: i32, operation: &str) -> Box<dyn std::error::Error> {
        Box::new(self.codec_failure(code, operation))
    }

    #[cold]
    pub(super) fn codec_failure(&self, code: i32, operation: &str) -> io::Error {
        let details = self.error_details(code);
        let message = details
            .message
            .split(|&byte| byte == 0)
            .next()
            .unwrap_or_default();
        match codec_error(details.path, code, message, operation) {
            Ok(bytes) => io::Error::other(String::from_utf8_lossy(&bytes).into_owned()),
            Err(error) => error,
        }
    }
}

/// One interleaved S16 stereo buffer per reader. Keep the alignment of
/// native sample planes and lend only the requested frames to the codec.
#[derive(Default)]
struct Pcm(Vec<i16>);

impl Pcm {
    fn prepare(&mut self, frames: i32) -> DecodeResult<&mut [i16]> {
        // AVFrame linesize is a signed byte count.
        if !(1..=i32::MAX / 4).contains(&frames) {
            return Err("Invalid converted audio frame".into());
        }
        let samples = frames as usize * 2;
        const ALIGN: usize = 64;
        let size = samples + ALIGN / size_of::<i16>() - 1;
        if size > self.0.len() {
            self.0.try_reserve(size - self.0.len())?;
            self.0.resize(size, 0);
        }
        let start = self.0.as_ptr().align_offset(ALIGN);
        Ok(&mut self.0[start..start + samples])
    }
}

struct AudioFrame {
    input: i32,
    time_base: f64,
}

trait FrameSink {
    type Buffer;
    const VIDEO: bool;
    fn receive(codec: &mut Codec, buffer: &mut Self::Buffer) -> io::Result<DecodedFrame>;
    fn convert(
        &self,
        codec: &mut Codec,
        time: &mut Timeline,
        frame: &DecodedFrame,
        time_base: f64,
        buffer: &mut Self::Buffer,
    ) -> DecodeResult<()>;
    fn end(&self) {}
}

trait Sink: FrameSink + Send + Sync + 'static {
    fn start(
        codec: &mut Codec,
        buffer: &Self::Buffer,
        quit: &DecoderStop,
    ) -> io::Result<(Track, TimestampMode)>;
    fn request(&self, eof: bool) -> Request;
    fn stop(&self);
}

#[derive(Debug, PartialEq, Eq)]
enum AudioIssue {
    Negative(i64),
    Gap { expected: i64, received: i64 },
}

trait AudioTarget {
    fn format_changed(&self) {}
    fn publish_pcm(
        &self,
        time: &mut Timeline,
        frame: &AudioFrame,
        samples: &[i16],
    ) -> Result<Option<AudioIssue>, &'static str>;
}

impl AudioTarget for Stream {
    fn format_changed(&self) {
        self.format_changed();
    }

    fn publish_pcm(
        &self,
        time: &mut Timeline,
        frame: &AudioFrame,
        samples: &[i16],
    ) -> Result<Option<AudioIssue>, &'static str> {
        if !samples.len().is_multiple_of(2) {
            return Err("Incomplete stereo frame");
        }
        let count = i32::try_from(samples.len() / 2).map_err(|_| "Audio block too large")?;
        // Input timestamps follow the source, but the queue counts
        // interleaved samples at the stream's fixed output rate.
        let rate = i32::try_from(self.rate).map_err(|_| "Invalid audio buffer")?;
        let received = time.audio_block(rate, frame.input, count, frame.time_base)?;
        if received < 0 {
            return Ok(Some(AudioIssue::Negative(received)));
        }
        if !samples.is_empty() {
            let expected = self.write(samples, received);
            if expected != received {
                return Ok(Some(AudioIssue::Gap { expected, received }));
            }
        }
        Ok(None)
    }
}

struct AudioConversion {
    track: Track,
    resampler: Resampler,
    pcm: Pcm,
}

impl From<super::startup::AudioInfo> for AudioConversion {
    fn from(info: super::startup::AudioInfo) -> Self {
        Self {
            track: info.track,
            resampler: info.resampler,
            pcm: Pcm::default(),
        }
    }
}

impl Sink for Stream {
    fn start(
        _: &mut Codec,
        buffer: &Self::Buffer,
        _: &DecoderStop,
    ) -> io::Result<(Track, TimestampMode)> {
        // Audio has to be ready before publishing its length and gain.
        Ok((buffer.track, TimestampMode::Normal))
    }
    fn request(&self, eof: bool) -> Request {
        self.request(eof)
    }
    fn stop(&self) {
        self.stop();
    }
}

impl<T: AudioTarget> FrameSink for T {
    type Buffer = AudioConversion;
    fn receive(codec: &mut Codec, buffer: &mut Self::Buffer) -> io::Result<DecodedFrame> {
        codec.receive_audio(&mut buffer.resampler)
    }
    const VIDEO: bool = false;

    fn convert(
        &self,
        codec: &mut Codec,
        time: &mut Timeline,
        frame: &DecodedFrame,
        time_base: f64,
        buffer: &mut Self::Buffer,
    ) -> DecodeResult<()> {
        match frame.audio {
            AudioStatus::Ready => {}
            AudioStatus::MissingPlane => return Err("Missing decoded audio plane".into()),
            _ => return Err("Invalid decoded audio frame".into()),
        }
        let AudioConversion {
            track,
            resampler,
            pcm,
        } = buffer;
        let mut capacity = frame.capacity;
        let frame = AudioFrame {
            input: frame.input,
            time_base,
        };
        let mut retry = false;
        loop {
            if capacity < 0 {
                return Err(codec.failure(capacity, "swr_get_out_samples"));
            }
            if capacity == 0 {
                break;
            }
            let samples = pcm.prepare(capacity)?;
            let count = codec.convert_audio(resampler, samples)?;
            if count < 0 {
                let error = count;
                if retry || error != track.input_changed {
                    return Err(codec.failure(error, "swr_convert_frame"));
                }
                if time.has_audio() {
                    self.format_changed();
                }
                codec.reconfigure_audio(resampler)?;
                // Only a new resampler invalidates the capacity reported
                // with the decoded frame. Query again before borrowing PCM.
                capacity = codec.audio_capacity(resampler)?;
                retry = true;
                continue;
            }
            // A successful conversion advances input time even if the
            // resampler buffered the whole frame. Never replay a stale tail.
            let written = samples
                .get(..count as usize * 2)
                .ok_or("Invalid converted audio frame")?;
            if let Some(issue) = self.publish_pcm(time, &frame, written)? {
                let (level, message) = match issue {
                    AudioIssue::Negative(at) => (
                        Level::Warning,
                        format!("Ignoring audio frame at negative sample index {at}."),
                    ),
                    AudioIssue::Gap { expected, received } => (
                        Level::Debug,
                        format!("Audio gap. Expected sample {expected}, received {received}."),
                    ),
                };
                codec.diagnostic(level, message.into_bytes())?;
            }
            break;
        }
        Ok(())
    }
}

// Every decoder keeps its own conversion context across packets and
// seeks. Padded output widths can coincide for different source sizes.
struct VideoConversion {
    source: (i32, i32, i32),
    scaler: VideoScaler,
}

impl Sink for Video {
    fn start(
        codec: &mut Codec,
        _: &Self::Buffer,
        quit: &DecoderStop,
    ) -> io::Result<(Track, TimestampMode)> {
        // Publish the picture queue before opening a potentially slow file.
        codec.open_video(quit)
    }
    fn request(&self, eof: bool) -> Request {
        self.request(eof)
    }
    fn stop(&self) {
        self.stop();
    }
}

impl FrameSink for Video {
    type Buffer = Option<VideoConversion>;
    fn receive(codec: &mut Codec, _: &mut Self::Buffer) -> io::Result<DecodedFrame> {
        codec.receive_video()
    }
    const VIDEO: bool = true;

    fn convert(
        &self,
        codec: &mut Codec,
        time: &mut Timeline,
        frame: &DecodedFrame,
        _time_base: f64,
        conversion: &mut Self::Buffer,
    ) -> DecodeResult<()> {
        if let Some(mut rgb) = self.acquire(frame.width, frame.height, time.position)? {
            let source = (frame.width, frame.height, frame.pixel_format);
            if conversion
                .as_ref()
                .is_none_or(|current| current.source != source)
            {
                // Release the old context first, including on allocation failure.
                *conversion = None;
                *conversion = Some(VideoConversion {
                    source,
                    scaler: codec.video_scaler()?,
                });
            }
            let scaler = conversion
                .as_mut()
                .map(|current| &mut current.scaler)
                .ok_or("Cannot initialize video conversion")?;
            let rows = codec.convert_video(scaler, &mut rgb.pixels, rgb.width * 3)?;
            // This picture already consumed its presentation timestamp.
            // Never publish a partial conversion or reuse its slot.
            if rows < 0 {
                return Err(codec.failure(rows, "sws_scale"));
            }
            if rows != frame.height {
                return Err("Incomplete video frame".into());
            }
            self.push(rgb);
        }
        Ok(())
    }
    fn end(&self) {
        self.push(Default::default());
    }
}

// FFmpeg can poll this flag while it owns the calling thread, including
// during discovery, before any packet reaches the Rust decoder loop.
#[derive(Default)]
#[repr(transparent)]
pub struct DecoderStop(AtomicBool);

impl DecoderStop {
    pub(crate) fn request(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub(crate) fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

struct Reader<Q: Sink> {
    stop: Arc<DecoderStop>,
    queue: Arc<Q>,
    worker: Option<JoinHandle<()>>,
}

impl<Q: Sink> Drop for Reader<Q> {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Only the backing file determines the song length displayed in the
/// playlist. The mix can have longer stems and can change length at EOF.
fn duration_with(
    chart: &Chart,
    opened: Option<f64>,
    probe: impl FnOnce(&[u8]) -> io::Result<f64>,
) -> f64 {
    let cached = chart.cached_duration();
    if cached >= 1. || cached.is_nan() {
        return cached;
    }
    let duration = match opened.map_or_else(|| probe(chart.music.backing_audio()), Ok) {
        Ok(value) => value,
        Err(error) => {
            use crate::logging::{
                record,
                types::{Level, System},
            };
            record(
                System::SONGS,
                Level::Warning,
                format!("Couldn't open file for calculating duration. FFMPEG error={error}")
                    .as_bytes(),
            );
            return 0.;
        }
    };
    chart.set_cached_duration(duration);
    duration
}

impl Chart {
    pub fn duration_seconds(&self) -> f64 {
        self.resolve_duration(None)
    }

    pub(crate) fn resolve_duration(&self, opened: Option<f64>) -> f64 {
        duration_with(self, opened, Self::probe_duration)
    }

    pub(crate) fn probe_duration(filename: &[u8]) -> io::Result<f64> {
        let filename = media_path(filename)?;
        let stop = DecoderStop::default();
        let mut codec = make_codec(&filename, &stop)?;
        codec.probe_duration()
    }
}

fn media_path(filename: &[u8]) -> io::Result<CString> {
    // Match the native path convention (UTF-8 on Windows, raw bytes on Unix).
    crate::library::native_path(filename)?;
    CString::new(filename).map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
}

fn make_codec<'a>(filename: &'a CStr, stop: &'a DecoderStop) -> io::Result<Codec<'a>> {
    let codec = Codec::file(filename, stop);
    super::startup::initialize();
    Ok(codec)
}

impl<Q: Sink> Reader<Q> {
    fn cancel(&mut self) {
        if !self.stop.stopped() {
            self.stop.request();
            self.queue.stop();
        }
    }

    fn start(
        filename: &[u8],
        prepare: impl FnOnce(&mut Codec) -> io::Result<(Q, Q::Buffer)> + Send + 'static,
    ) -> io::Result<Self> {
        let filename = media_path(filename)?;
        let name = if Q::VIDEO { "video" } else { "audio" };
        // Audio must return the gain and duration or the open error before
        // the mixer attaches. Video still opens asynchronously in run().
        let (ready, result) = mpsc::sync_channel(1);
        let stop = Arc::new(DecoderStop::default());
        let cancel = Arc::clone(&stop);
        let worker = thread::Builder::new().name(name.into()).spawn(move || {
            let open = || -> io::Result<_> {
                let mut codec = make_codec(&filename, &cancel)?;
                let (queue, buffer) = prepare(&mut codec)?;
                Ok((codec, buffer, Arc::new(queue)))
            };
            // The worker alone owns the codec. Discard it on unwind and
            // notify either the waiting opener or the already attached mixer.
            use std::panic::AssertUnwindSafe;
            match crate::cli::catch_task(AssertUnwindSafe(open))
                .unwrap_or_else(|e| Err(io::Error::other(e)))
            {
                Ok((mut codec, buffer, queue)) => {
                    if ready.send(Ok(Arc::clone(&queue))).is_err() {
                        return;
                    }
                    if let Err(error) = crate::cli::catch_task(AssertUnwindSafe(|| {
                        run(
                            &mut codec,
                            buffer,
                            queue.as_ref(),
                            &cancel,
                            filename.to_bytes(),
                        );
                    })) {
                        queue.stop();
                        record_message(
                            System::FFMPEG,
                            Level::Error,
                            format!("{name} decoder stopped: {error}"),
                        );
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            }
        })?;
        let startup = result
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("Decoder stopped during startup")));
        match startup {
            Ok(queue) => Ok(Self {
                stop,
                queue,
                worker: Some(worker),
            }),
            Err(error) => {
                let _ = worker.join();
                Err(error)
            }
        }
    }
}

pub struct AudioReader(Reader<Stream>);
pub struct VideoReader {
    reader: Reader<Video>,
    picture: Picture,
}

pub(super) fn has_gain(filename: &[u8], stop: &DecoderStop) -> io::Result<bool> {
    let path = media_path(filename)?;
    let mut codec = make_codec(&path, stop)?;
    codec.probe_duration()?;
    let tags = codec.gain_tags()?;
    Ok(!tags.r128.is_empty() || tags.gain().source != super::GainSource::NoneFound)
}

impl AudioReader {
    pub(super) fn cancel(&mut self) {
        self.0.cancel();
    }

    pub(super) fn open(filename: &[u8], capacity: usize, rate: u32) -> io::Result<Self> {
        if capacity == 0 || rate == 0 || rate > i32::MAX as u32 {
            return Err(io::Error::other("Invalid audio buffer"));
        }
        let reader = Reader::start(filename, move |codec| {
            let info = codec.open_audio(rate as i32)?;
            let mut samples = stream(capacity, rate);
            let gain = if crate::settings::normalize_songs() {
                let tags = codec.gain_tags()?;
                super::decoder::track_gain(tags.gain())
            } else {
                Some(1.)
            };
            samples.configure(info.duration, gain.unwrap_or(1.));
            Ok((samples, AudioConversion::from(info)))
        })?;
        Ok(Self(reader))
    }

    pub fn samples(&self) -> &Stream {
        &self.0.queue
    }
}

impl VideoReader {
    pub(crate) fn cancel(&mut self) {
        self.reader.cancel();
    }

    /// Keep the chart's native filename bytes and video gap together from
    /// the first browser preview through gameplay and reloads.
    pub(crate) fn from_chart(chart: &Chart) -> io::Result<Self> {
        Self::open(&chart.video.bytes, chart.info.video_gap)
    }

    pub(super) fn open(filename: &[u8], gap: f64) -> io::Result<Self> {
        let reader = Reader::start(filename, move |_| Ok((video_queue(gap), None)))?;
        Ok(Self {
            reader,
            picture: Picture::new(),
        })
    }

    pub fn frames(&self) -> &Video {
        &self.reader.queue
    }

    pub fn finish_upload(&mut self, frame: Raster, uploaded: bool) {
        self.picture
            .finish_upload(&self.reader.queue, frame, uploaded);
    }

    pub fn opacity(&mut self, time: f64) -> f32 {
        self.picture.opacity(&self.reader.queue, time)
    }
}

/// Use the same path spelling as other decoder diagnostics. Native
/// filenames and FFmpeg's local error text can contain non-UTF-8 bytes.
fn codec_error(path: &[u8], code: i32, message: &[u8], function: &str) -> io::Result<Vec<u8>> {
    use std::io::Write;
    let mut text = b"Error processing file=".to_vec();
    text.extend(crate::assets::locations().label_bytes(path)?);
    write!(text, ", error={code}(")?;
    text.extend_from_slice(message);
    write!(text, "), in function={function}.")?;
    Ok(text)
}

fn error_message(message: &str, video: Option<&[u8]>) -> io::Result<Vec<u8>> {
    let mut bytes = format!("Error={message}").into_bytes();
    if let Some(filename) = video {
        bytes.extend_from_slice(b", reading file=");
        bytes.extend(crate::assets::locations().label_bytes(filename)?);
    }
    bytes.push(b'.');
    Ok(bytes)
}

fn run<Q: Sink>(
    codec: &mut Codec,
    mut buffer: Q::Buffer,
    out: &Q,
    quit: &DecoderStop,
    filename: &[u8],
) {
    // Resolve display paths only on errors. Keep platform path bytes intact
    // even when a native filename is not valid UTF-8.
    let report = |codec: &Codec, message: &str| {
        // An interrupted open or read is an ordinary screen transition.
        if !quit.stopped()
            && let Ok(bytes) = error_message(message, Q::VIDEO.then_some(filename))
        {
            let _ = codec.diagnostic(Level::Error, bytes);
        }
    };
    if quit.stopped() {
        return;
    }
    let (track, mode) = match Q::start(codec, &buffer, quit) {
        Ok(info) => info,
        Err(error) => {
            report(codec, &error.to_string());
            return;
        }
    };
    let mut time = timeline();
    let mut eof = false;
    while !quit.stopped() {
        let request = out.request(eof);
        eof = false;
        match request.action {
            Action::Seek => match codec.seek(request.seconds, Q::VIDEO) {
                Ok(()) => {
                    time.after_seek(mode);
                    if !Q::VIDEO {
                        time.errors = 0;
                    }
                }
                Err(error) => {
                    report(codec, &error.to_string());
                    if Q::VIDEO {
                        return;
                    }
                    eof = time.failed(true);
                }
            },
            Action::Decode => match decode(codec, track, out, &mut time, mode, quit, &mut buffer) {
                Ok(Status::End) => eof = true,
                Ok(_) => time.errors = 0,
                Err(error) => {
                    report(codec, &error.to_string());
                    eof = time.failed(false);
                    if eof && Q::VIDEO {
                        report(codec, "Terminating due to multiple errors.");
                        return;
                    }
                }
            },
            Action::Stop => return,
        }
    }
}

fn decode<Q: FrameSink>(
    codec: &mut Codec,
    track: Track,
    out: &Q,
    time: &mut Timeline,
    mode: TimestampMode,
    quit: &DecoderStop,
    buffer: &mut Q::Buffer,
) -> DecodeResult {
    while !quit.stopped() {
        let read = codec.read_packet()?;
        let packet = track
            .packet(read, time)
            .map_err(|error| codec.failure(error, "av_read_frame"))?;
        let dts = match packet {
            Packet::Skip => continue,
            Packet::Send(timestamp) => Some(timestamp),
            // Drain the pictures whose AVI timestamps are still pending.
            // Other streams retain the desktop player's EOF marker and fade.
            Packet::End if Q::VIDEO && time.pending_avi() => None,
            Packet::End => {
                out.end();
                return Ok(Status::End);
            }
        };
        let mut retry = false;
        loop {
            let code = codec.send_packet(dts.is_none())?;
            let status = track.check(codec, code, retry, "avcodec_send_packet")?;
            if status == Status::End {
                return Ok(Status::End);
            }
            // A rejected packet has no picture. Commit its presentation
            // slot only once, after a successful send (including a retry).
            if mode == TimestampMode::AviH264
                && status == Status::Ready
                && let Some(timestamp) = dts
            {
                time.avi_packet(timestamp);
            }
            // EAGAIN means the same packet must be sent again after
            // draining all available frames from the codec.
            while !quit.stopped() {
                let frame = Q::receive(codec, buffer)?;
                match track.check(codec, frame.result, false, "avcodec_receive_frame")? {
                    Status::End => return Ok(Status::End),
                    Status::Ready => {
                        let scale =
                            super::decoder::seconds_per_tick(frame.numerator, frame.denominator);
                        time.timestamp(frame.pts, frame.start, scale);
                        out.convert(codec, time, &frame, scale, buffer)?;
                    }
                    _ => break,
                }
            }
            if status != Status::Again || quit.stopped() {
                return Ok(if dts.is_none() {
                    Status::End
                } else {
                    Status::Ready
                });
            }
            retry = true;
        }
    }
    Ok(Status::Ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{Duration, Instant};

    fn wait_for<T>(mut read: impl FnMut() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(value) = read() {
                return value;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "decoder stalled");
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn decoder_startup_panic_is_reported_to_the_caller() {
        let Err(error) = Reader::<Stream>::start(b"test.ogg", |_| panic!("bad decoder")) else {
            panic!("expected decoder startup failure");
        };
        assert!(error.to_string().contains("bad decoder"), "{error}");
    }

    #[test]
    fn resampling_tracks_channel_and_sample_rate_changes() {
        let reader =
            AudioReader::open(b"tests/replays/channel-change.aac", 144_000, 48_000).unwrap();
        let mut pcm = [0.0; 33_000];
        wait_for(|| {
            reader.samples().preview(&mut pcm, 1.0);
            pcm[31_000..].iter().any(|&v| v != 0.0).then_some(())
        });
        // The middle AAC segment switches to mono at half the pitch.
        for (start, expected) in [(3000, 44), (14000, 22), (26000, 44)] {
            let crossings = pcm[start..=start + 4800]
                .windows(2)
                .filter(|s| s[0] < 0.0 && s[1] >= 0.0)
                .count();
            assert!(
                crossings.abs_diff(expected) <= 2,
                "{crossings} crossings at {start}"
            );
        }
    }

    #[test]
    fn untimed_avi_presents_every_delayed_picture_even_after_rewind() {
        let reader = VideoReader::open(b"tests/replays/reordered.avi", 0.0).unwrap();
        let frames = reader.frames();
        for _ in 0..2 {
            assert!(frames.take(-1.0).pixels.is_empty());
            for i in 0..25 {
                let timestamp = f64::from(i) / 25.0;
                let frame = wait_for(|| {
                    let picture = frames.take(timestamp + 0.02);
                    (!picture.pixels.is_empty()).then_some(picture)
                });
                assert!((frame.timestamp - timestamp).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn pcm_reuses_aligned_storage_but_exposes_only_the_current_stereo_frames() {
        let mut pcm = Pcm::default();
        for frames in [1, 257, 2048] {
            let buffer = pcm.prepare(frames).unwrap();
            assert_eq!(buffer.len(), frames as usize * 2);
            let base = buffer.as_ptr();
            assert_eq!(base.align_offset(64), 0);
            let short = pcm.prepare(1).unwrap();
            assert_eq!(short.as_ptr(), base);
            assert_eq!(short.len(), 2);
        }
        for invalid in [0, -1, i32::MAX / 4 + 1] {
            assert!(pcm.prepare(invalid).is_err());
        }
    }

    #[test]
    fn only_a_selected_keyframe_resumes_after_a_transport_seek() {
        let track = Track {
            index: 3,
            end: -7,
            again: -3,
            input_changed: -8,
        };
        let mut time = timeline();
        time.after_seek(TimestampMode::Transport);
        let mut read = |stream, keyframe| {
            track.packet(
                EncodedPacket {
                    dts: -1,
                    stream,
                    keyframe,
                },
                &mut time,
            )
        };
        assert_eq!(read(-3, true), Err(-3));
        assert_eq!(read(-7, false), Ok(Packet::End));
        assert_eq!(read(0, true), Ok(Packet::Skip));
        assert_eq!(read(3, false), Ok(Packet::Skip));
        assert_eq!(read(5, true), Ok(Packet::Skip));
        assert_eq!(read(3, true), Ok(Packet::Send(-1)));
        assert_eq!(read(2, false), Ok(Packet::Skip));
        assert_eq!(read(3, false), Ok(Packet::Send(-1)));
    }

    #[test]
    fn retry_rejects_both_terminal_and_busy_codes() {
        let track = Track {
            index: 3,
            end: -7,
            again: -3,
            input_changed: -8,
        };
        for retry in [false, true] {
            assert_eq!(track.status(0, retry), Ok(Status::Ready));
            assert_eq!(track.status(-9, retry), Err(-9));
        }
        assert_eq!(track.status(-3, false), Ok(Status::Again));
        assert_eq!(track.status(-7, false), Ok(Status::End));
        assert_eq!(track.status(-3, true), Err(-3));
        assert_eq!(track.status(-7, true), Err(-7));
    }

    #[test]
    fn media_filenames_keep_path_bytes_separate_from_the_ffmpeg_terminator() {
        for name in [
            b"".as_slice(),
            "Concert/été 2024.avi".as_bytes(),
            #[cfg(unix)]
            b"song\xff.ogg",
        ] {
            let path = media_path(name).unwrap();
            assert_eq!(path.to_bytes(), name);
            assert_eq!(path.to_bytes_with_nul().len(), name.len() + 1);
            assert_eq!(path.to_bytes_with_nul().last(), Some(&0));
        }
    }

    #[test]
    fn decoder_messages_include_the_movie_name_only_for_video() {
        assert_eq!(
            codec_error(b"", -2, b"missing \xff", "av_read_frame").unwrap(),
            b"Error processing file=<blank>, error=-2(missing \xff), in function=av_read_frame."
        );
        #[cfg(unix)]
        assert_eq!(
            codec_error(b"clip\xfe.ogg", -22, b"invalid", "av_seek_frame").unwrap(),
            b"Error processing file=clip\xfe.ogg, error=-22(invalid), in function=av_seek_frame."
        );
        assert_eq!(
            error_message("bad packet", None).unwrap(),
            b"Error=bad packet."
        );
        assert_eq!(
            error_message("bad packet", Some(b"demo.avi")).unwrap(),
            b"Error=bad packet, reading file=demo.avi."
        );
        assert_eq!(
            error_message("bad packet", Some(b"")).unwrap(),
            b"Error=bad packet, reading file=<blank>."
        );
    }

    #[test]
    fn resampled_seek_uses_the_output_stream_rate_and_source_time_base() {
        let stream = stream(4096, 32000);
        let mut clock = timeline();
        clock.after_seek(TimestampMode::Normal);
        clock.timestamp(441, 0, 1. / 44100.);
        let frame = AudioFrame {
            input: 441,
            time_base: 1. / 44100.,
        };
        let block = [0; 640];
        assert_eq!(
            stream.publish_pcm(&mut clock, &frame, &block),
            Ok(Some(AudioIssue::Gap {
                expected: 0,
                received: 640
            }))
        );
        assert_eq!(clock.frames, 640);
        assert_eq!(stream.lock().write, 1280);
        assert_eq!(stream.publish_pcm(&mut clock, &frame, &block), Ok(None));
        assert_eq!(clock.frames, 960);
    }

    #[test]
    fn only_converted_stereo_pairs_reach_the_ring_and_advance_the_output_clock() {
        let stream = stream(128, 48000);
        let frame = AudioFrame {
            input: 6,
            time_base: 1. / 44100.,
        };
        let mut clock = timeline();
        assert!(stream.publish_pcm(&mut clock, &frame, &[1]).is_err());
        assert_eq!(clock.frames, -1);
        assert_eq!(stream.publish_pcm(&mut clock, &frame, &[]), Ok(None));
        assert_eq!(clock.frames, 0);
        let mut samples = [32767, -32767, 0, 0];
        assert_eq!(stream.publish_pcm(&mut clock, &frame, &samples), Ok(None));
        samples.fill(0);
        assert_eq!(clock.frames, 2);
        let mut out = [0.; 4];
        assert!(stream.read(&mut out, 0, 1.));
        assert_eq!(out, [1., -1., 0., 0.]);

        clock.after_seek(TimestampMode::Normal);
        clock.timestamp(12, 0, 1. / 48000.);
        assert_eq!(
            stream.publish_pcm(&mut clock, &frame, &[3, 5]),
            Ok(Some(AudioIssue::Gap {
                expected: 4,
                received: 24
            }))
        );
        clock.after_seek(TimestampMode::Normal);
        clock.timestamp(-12, 0, 1. / 48000.);
        assert_eq!(
            stream.publish_pcm(&mut clock, &frame, &[7, 9]),
            Ok(Some(AudioIssue::Negative(-22)))
        );
        assert_eq!(stream.lock().write, 26);
    }
}

#[cfg(test)]
mod duration_tests {
    use super::*;
    use crate::library::empty_chart;

    #[test]
    fn duration_uses_the_header_or_open_reader_before_a_separate_probe() {
        let chart = empty_chart(0);
        chart.set_cached_duration(74.);
        let fail = |_: &[u8]| -> std::io::Result<f64> { panic!("unexpected probe") };
        assert_eq!(duration_with(&chart, Some(93.), fail), 74.);
        chart.set_cached_duration(f64::NAN);
        assert!(duration_with(&chart, Some(93.), fail).is_nan());
        chart.set_cached_duration(0.6);
        assert_eq!(duration_with(&chart, Some(93.), fail), 93.);
        assert_eq!(chart.cached_duration(), 93.);
    }

    #[test]
    fn playlist_and_preview_share_the_probed_length_without_editing_the_chart() {
        let song = crate::library::Song::new(empty_chart(0));
        let queued = song.clone();
        let song = song.read().unwrap();
        let queued = queued.read().unwrap();
        let info = &song.info;
        assert!(song.needs_preview_duration());
        assert_eq!(duration_with(&queued, None, |_| Ok(78.25)), 78.25);
        assert_eq!(info.title, "");
        assert_eq!(song.duration_seconds(), 78.25);
        assert!(!song.needs_preview_duration());
        assert_eq!(song.cache_header().unwrap().duration, 0.);
    }

    #[test]
    fn failed_and_short_durations_retry_the_background_stem_only() {
        let mut chart = empty_chart(0);
        chart.music.set_track("Vocals", b"lead.ogg");
        chart.music.set_track("background", b"mix.ogg");
        chart.set_cached_duration(0.5);
        let length = duration_with(&chart, None, |file| {
            assert_eq!(file, b"mix.ogg");
            Err(io::Error::other("missing file"))
        });
        assert_eq!(length, 0.);
        assert_eq!(chart.cached_duration(), 0.5);
        assert_eq!(duration_with(&chart, None, |_| Ok(0.7)), 0.7);
        assert_eq!(duration_with(&chart, None, |_| Ok(1.)), 1.);
        assert_eq!(duration_with(&chart, None, |_| panic!()), 1.);
    }
}
