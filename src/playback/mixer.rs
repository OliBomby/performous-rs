//! A playing song has one callback-owned mixer and a transport shared
//! with the renderer and scoring thread. A seek never borrows the mixer.
use super::alternates::{Alternates, Mix};
use super::{AudioClock, Stream, audio_clock, fade};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU64, Ordering};

/// Shared by the stage and this song's transport. A positive correction
/// delays the chart without seeking the media or changing the song files.
#[derive(Clone, Default)]
pub(crate) struct SongGap(Arc<AtomicI32>);

impl SongGap {
    pub(crate) fn set_ms(&self, ms: i32) {
        self.0.store(ms.clamp(-60_000, 60_000), Ordering::Relaxed);
    }

    pub(crate) fn ms(&self) -> i32 {
        self.0.load(Ordering::Relaxed)
    }

    pub(crate) fn seconds(&self) -> f64 {
        f64::from(self.ms()) / 1000.
    }
}

pub struct Transport {
    cursor: AtomicI64,
    // The cursor advances with each audio block. Keep the last seek destination
    // separately so late scoring ticks can distinguish a jump from normal lag.
    seek_start: AtomicU64,
    pub(super) gap: SongGap,
    clock: AudioClock,
    rate: f64,
    durations: Vec<Arc<AtomicU64>>,
    pub(super) alternates: Option<Alternates>,
    preview: bool,
    suppress: AtomicBool,
}

pub fn transport(rate: u32, preview: bool, suppress: bool) -> Transport {
    Transport {
        cursor: AtomicI64::new(0),
        seek_start: AtomicU64::new(0),
        gap: SongGap::default(),
        clock: audio_clock(),
        rate: f64::from(rate),
        durations: Vec::new(),
        alternates: None,
        preview,
        suppress: AtomicBool::new(suppress),
    }
}

impl Transport {
    pub fn seek(&self, time: f64) {
        let position = time * self.rate * 2.0;
        if position.abs() < 9223372036854775808.0 {
            self.seek_start.store(time.to_bits(), Ordering::Release);
            self.cursor.store(position as i64, Ordering::Release);
        }
    }

    pub fn skip(&self, offset: f64) {
        self.seek((self.position() + offset).clamp(0.0, self.duration()));
    }

    pub fn position(&self) -> f64 {
        self.clock.position()
    }

    pub(super) fn chart_position(&self) -> f64 {
        self.position() - self.gap.seconds()
    }

    pub(super) fn scoring_position(&self) -> (f64, f64) {
        (
            self.position(),
            f64::from_bits(self.seek_start.load(Ordering::Acquire)),
        )
    }

    pub fn duration(&self) -> f64 {
        self.durations.iter().fold(0.0_f64, |end, duration| {
            end.max(f64::from_bits(duration.load(Ordering::Relaxed)))
        })
    }
    pub fn preview(&self) -> bool {
        self.preview
    }
    pub fn toggle_center(&self) {
        self.suppress.fetch_xor(true, Ordering::Relaxed);
    }

    pub(super) fn cycle_audio(&self) -> Option<String> {
        self.alternates.as_ref()?.cycle()
    }

    pub fn prepare_track(&self, stream: &Stream, name: &str) -> super::types::Preparation {
        use super::types::Preparation;
        let pos = self.cursor.load(Ordering::Acquire);
        if !stream.prepare(pos) {
            Preparation::Waiting
        } else if name == "background" && self.preview && pos > 0 {
            Preparation::Analyze
        } else {
            Preparation::Ready
        }
    }

    fn seconds(&self, samples: i64) -> f64 {
        samples as f64 / self.rate / 2.0
    }

    fn advance(&self, count: usize) -> i64 {
        let position = self.cursor.fetch_add(count as i64, Ordering::AcqRel);
        self.clock
            .sync(self.seconds(position), self.seconds(count as i64));
        position
    }
}

struct Track {
    name: String,
    stream: Stream,
    level: f64,
    pitch: f64,
    bend: super::bend::Bend,
}

pub struct Mixer {
    tracks: Vec<Track>,
    source: Mix,
    samples: Vec<f32>,
    scratch: Vec<f32>,
    level: f64,
    speed: f64,
}

pub fn mixer(rate: u32, fade_time: f64) -> Mixer {
    Mixer {
        tracks: Vec::new(),
        source: Mix::Chart,
        samples: Vec::new(),
        scratch: Vec::new(),
        level: 0.0,
        speed: 1.0 / f64::from(rate) / fade_time,
    }
}

impl Mixer {
    pub(super) fn prepare_buffer(&mut self, samples: usize) {
        self.samples.resize(samples, 0.);
        self.scratch.resize(samples, 0.);
    }

    #[cfg(test)]
    pub(super) fn buffer_size(&self) -> usize {
        self.samples.capacity()
    }

    /// The decoder and this track share the same PCM ring and wakeups.
    pub fn attach(&mut self, time: &mut Transport, name: String, stream: &Stream) {
        time.durations.push(Arc::clone(&stream.duration));
        self.tracks.push(Track {
            name,
            stream: stream.clone(),
            level: 1.0,
            pitch: 0.0,
            bend: super::bend::Bend::new(stream.rate),
        });
    }

    pub fn track_level(&mut self, name: &str, level: f64) {
        self.mix_track(name, level, None);
    }

    pub(super) fn mix_track(&mut self, name: &str, level: f64, bend: Option<f64>) {
        // Gain and bend in a stage command address the same first matching stem.
        if let Some(track) = self.tracks.iter_mut().find(|t| t.name == name) {
            track.level = level;
            if let Some(pitch) = bend {
                track.pitch = pitch;
            }
        }
    }

    pub fn pitch_bend(&mut self, name: &str, pitch: f64) {
        if let Some(track) = self.tracks.iter_mut().find(|t| t.name == name) {
            track.pitch = pitch;
        }
    }

    pub fn crossfade(&mut self, next: &Mixer) {
        self.speed = -next.speed;
    }
    pub fn fade_out(&mut self, speed: f64) {
        self.speed = -speed;
    }

    pub fn render(&mut self, time: &Transport, output: &mut [f32], volume: u32) -> bool {
        let position = time.advance(output.len());
        let volume = volume as f32 / 100.;
        let suppress = || time.suppress.load(Ordering::Relaxed) && !time.preview;
        if let Some(alternates) = &time.alternates {
            alternates.update(&mut self.source, position, output.len());
        }
        // A countdown block may start before zero. Keep the original
        // buffer clearing and offset rules until playback has started.
        if let [track] = self.tracks.as_slice()
            && !track.bend.active(track.pitch)
            && matches!(self.source, Mix::Chart)
            && position >= 0
            && self.level == 1.
            && self.speed == 0.
        {
            let playing = track
                .stream
                .mix_direct(output, position, track.level as f32, volume);
            if suppress() {
                super::suppress_center(output);
            }
            return playing;
        }
        self.samples.clear();
        self.samples.resize(output.len(), 0.0);
        let mut playing = false;
        if let Mix::File(other) = &self.source {
            other.read(&mut self.samples, position, 1.);
        }
        for (index, track) in self.tracks.iter_mut().enumerate() {
            // Advance every chart stem against the same cursor. Only these
            // original tracks determine when playback ends.
            playing |= match self.source {
                Mix::Chart if track.bend.active(track.pitch) && position >= 0 => {
                    self.scratch.resize(output.len(), 0.);
                    self.scratch.fill(0.);
                    let live = track.stream.read(&mut self.scratch, position, 1.);
                    if live {
                        track.bend.apply(&mut self.scratch, position, track.pitch);
                        super::add(&mut self.samples, &self.scratch, track.level as f32);
                    }
                    live
                }
                Mix::Chart => track
                    .stream
                    .read(&mut self.samples, position, track.level as f32),
                Mix::Instrumental(selected) if selected == index => {
                    track.stream.read(&mut self.samples, position, 1.)
                }
                _ => {
                    // A zero-gain read can still clear the shared buffer at a
                    // seek or countdown boundary. Move past this block silently.
                    let end = position.saturating_add(output.len() as i64);
                    track.stream.read(&mut [], end, 1.)
                }
            };
        }
        fade(
            output,
            &self.samples,
            &mut self.level,
            &mut self.speed,
            volume,
            suppress(),
        ) && playing
    }
}

#[derive(Default)]
pub struct Effect {
    position: Option<i64>,
}

pub fn effect() -> Box<Effect> {
    Box::default()
}

impl Effect {
    pub(super) fn active(&self) -> bool {
        self.position.is_some()
    }

    pub fn trigger(&mut self) {
        self.position = Some(0);
    }

    pub fn render_effect(&mut self, source: &Stream, output: &mut [f32], volume: u32) {
        let Some(position) = self.position.take() else {
            return;
        };
        if output.is_empty() {
            return;
        }
        if source.mix_direct(output, position, 1., volume as f32 / 100.0) {
            self.position = position.checked_add(output.len() as i64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::stream;

    #[test]
    fn previews_and_stage_start_with_one_backing_mix() {
        use crate::playback::{MIX_RATE, PlaybackMode, read_music};

        let dir = tempfile::tempdir().unwrap();
        let mut files = crate::library::types::Music::default();
        for name in ["background", "Instrumental", "Vocals"] {
            let path = dir.path().join(format!("{name}.aac"));
            std::fs::copy("tests/replays/channel-change.aac", &path).unwrap();
            files.set_track(name, path.as_os_str().as_encoded_bytes());
        }
        let check = |files: &crate::library::types::Music, mode, expected: &[(&str, f64)]| {
            let song = read_music(files, MIX_RATE, mode, false, 1., 0.).unwrap();
            let levels: Vec<_> = song
                .mixer
                .tracks
                .iter()
                .map(|t| (t.name.as_str(), t.level))
                .collect();
            assert_eq!(levels, expected);
        };
        let muted = PlaybackMode::Stage { mute_vocals: true };
        check(
            &files,
            PlaybackMode::Preview,
            &[("Instrumental", 1.), ("Vocals", 1.), ("background", 0.)],
        );
        check(
            &files,
            muted,
            &[("Instrumental", 1.), ("Vocals", 0.), ("background", 0.)],
        );
        let mut separate = files.clone();
        separate.set_track("Instrumental", b"");
        check(&separate, muted, &[("Vocals", 0.), ("background", 1.)]);
        files.set_track("Vocals", b"");
        check(
            &files,
            PlaybackMode::Preview,
            &[("Instrumental", 0.), ("background", 1.)],
        );
        check(&files, muted, &[("Instrumental", 1.), ("background", 0.)]);
    }

    #[test]
    fn cycling_mixes_keeps_the_cursor_stem_controls_and_original_end() {
        let mut time = transport(4, false, false);
        let mut mix = mixer(4, 0.);
        let mut original = stream(64, 4);
        original.configure(1.5, 1.);
        original.write(&[32767; 12], 0);
        mix.attach(&mut time, "background".into(), &original);
        assert_eq!(time.cycle_audio(), None);

        let other = stream(64, 4);
        other.write(&[0, 0, 0, 32767, 0, 0, -32767, 0, 0, 0, 0, 0], 0);
        time.seek(-0.25);
        let mut countdown = [0.; 4];
        assert!(mix.render(&time, &mut countdown, 100));
        assert_eq!(countdown, [1., 1., 0., 0.]);
        mix.source = Mix::File(other);
        mix.track_level("background", 0.5);
        let mut block = [0.; 2];
        assert!(mix.render(&time, &mut block, 100));
        assert_eq!(block, [0., 1.]);
        time.seek(0.75);
        block.fill(0.);
        assert!(mix.render(&time, &mut block, 100));
        assert_eq!(block, [-1., 0.]);
        mix.source = Mix::Chart;
        block.fill(0.);
        assert!(mix.render(&time, &mut block, 100));
        assert_eq!(block, [0.5, 0.5]);
        assert_eq!(time.duration(), 1.5);
        assert!(!mix.render(&time, &mut block, 100));
    }

    #[test]
    fn forward_seek_plays_the_requested_buffered_frame_immediately() {
        let source = stream(64, 4);
        source.write(&[32767, 0, 0, 32767, 0, 0], 0);
        let mut time = transport(4, false, false);
        let mut mix = mixer(4, 0.);
        mix.attach(&mut time, "backing".into(), &source);
        time.seek(0.25); // At 4 Hz the second stereo frame is on the right.
        let mut block = [0.; 2];
        assert!(mix.render(&time, &mut block, 100));
        assert_eq!(block, [0., 1.]);
    }

    #[test]
    fn whammy_bends_stereo_without_moving_the_song_clock() {
        let mut time = transport(1000, false, false);
        let mut mix = mixer(1000, 0.);
        let source = stream(2048, 1000);
        let pcm: Vec<i16> = (0..500).flat_map(|i| [50 * i, -50 * i]).collect();
        source.write(&pcm, 0);
        mix.attach(&mut time, "guitar".into(), &source);
        mix.render(&time, &mut [0.; 20], 100);
        mix.mix_track("guitar", 1., Some(1.));
        let mut block = [0.; 200];
        mix.render(&time, &mut block, 100);
        // Full deflection lowers pitch a whole tone. Measure the ramp slope
        // away from the crossfade between read heads.
        let ratio = (block[180] - block[120]) * 32767. / (30. * 50.);
        assert!((ratio - 0.891).abs() < 0.001, "pitch ratio {ratio}");
        assert!(block.as_chunks::<2>().0.iter().all(|[l, r]| *l == -*r));
        mix.pitch_bend("guitar", 0.);
        mix.render(&time, &mut [0.; 40], 100);
        let mut dry = [0.; 2];
        mix.render(&time, &mut dry, 100);
        assert_eq!(dry, [6500. / 32767., -6500. / 32767.]);
    }

    #[test]
    fn stage_gain_preserves_the_last_bend_and_the_first_matching_stem() {
        let mut time = transport(48000, false, false);
        let mut mix = mixer(48000, 0.);
        for name in ["bass", "guitar", "guitar"] {
            mix.attach(&mut time, name.into(), &stream(64, 48000));
        }
        mix.mix_track("guitar", 0.25, Some(-0.5));
        mix.mix_track("missing", 0.125, Some(1.));
        mix.mix_track("guitar", 0.75, None);
        let settings: Vec<_> = mix.tracks.iter().map(|t| (t.level, t.pitch)).collect();
        assert_eq!(settings, [(1., 0.), (0.75, -0.5), (1., 0.)]);
    }

    #[test]
    fn steady_single_stem_preserves_both_roundings_without_scratch_space() {
        for (preview, suppress) in [(false, false), (true, true), (false, true)] {
            for level in [-0.25, 0., 0.673, 1., 1.58] {
                let make = || {
                    let mut source = stream(257, 512);
                    source.configure(0.55, 1.5848932);
                    let pcm = (0..257)
                        .map(|i| (i * 11909 + 32768) as i16)
                        .collect::<Vec<_>>();
                    source.write(&pcm, 0);
                    source
                };
                let reference = make();
                let mut time = transport(512, preview, suppress);
                let mut mix = mixer(512, 0.);
                mix.attach(&mut time, "backing".into(), &make());
                mix.track_level("backing", level);
                mix.level = 1.;
                mix.speed = 0.;
                for (at, n, volume) in [
                    (0, 30, 0),
                    (30, 196, 19),
                    (226, 73, 147),
                    (299, 64, 100),
                    (7, 42, 53),
                    (49, 330, 32),
                    (562, 8, 77),
                ] {
                    time.seek(at as f64 / 1024.);
                    let mut expected = (0..n)
                        .map(|j| [-0., 0., -0.07, 0.241][j % 4])
                        .collect::<Vec<f32>>();
                    let mut actual = expected.clone();
                    let mut scratch = vec![0.; n];
                    let playing = reference.read(&mut scratch, at, level as f32);
                    fade(
                        &mut expected,
                        &scratch,
                        &mut 1.,
                        &mut 0.,
                        volume as f32 / 100.,
                        suppress && !preview,
                    );
                    assert_eq!(mix.render(&time, &mut actual, volume), playing);
                    assert!(
                        actual
                            .iter()
                            .zip(expected)
                            .all(|(a, b)| a.to_bits() == b.to_bits()),
                        "at {at}, level {level}, volume {volume}, preview {preview}, suppress {suppress}"
                    );
                }
                assert_eq!(mix.buffer_size(), 0);
            }
        }
    }

    #[test]
    fn effects_mix_without_per_hit_storage() {
        assert_eq!(
            std::mem::size_of::<Effect>(),
            std::mem::size_of::<Option<i64>>()
        );
    }

    #[test]
    fn effect_matches_two_pass_sum_across_wrap_retrigger_and_eof() {
        // The second multiply must round separately from the stream gain.
        for gain in [0.0, 0.673, 1.0, 1.5848932] {
            for volume in [0, 19, 53, 100, 147] {
                let make = || {
                    let mut source = stream(257, 512);
                    source.configure(0.55, gain);
                    let pcm = (0..257)
                        .map(|i| (i * 11909 + 32768) as i16)
                        .collect::<Vec<_>>();
                    source.write(&pcm, 0);
                    source
                };
                let (reference, source) = (make(), make());
                let mut hit = Effect::default();
                let mut position = None;
                for (i, n) in [30, 196, 74, 16, 110, 142, 128, 128, 64, 330, 16]
                    .into_iter()
                    .enumerate()
                {
                    if i == 0 || i == 3 || i == 9 {
                        hit.trigger();
                        position = Some(0);
                    }
                    let mut expected = (0..n)
                        .map(|j| [-0.0, 0., -0.07, 0.241][j % 4])
                        .collect::<Vec<_>>();
                    let mut actual = expected.clone();
                    if let Some(at) = position.take() {
                        let mut scratch = vec![0.; n];
                        if reference.read(&mut scratch, at, 1.) {
                            position = Some(at + n as i64);
                        }
                        super::super::add(&mut expected, &scratch, volume as f32 / 100.);
                    }
                    hit.render_effect(&source, &mut actual, volume);
                    assert_eq!(hit.position, position);
                    assert!(
                        actual
                            .iter()
                            .zip(expected)
                            .all(|(a, b)| a.to_bits() == b.to_bits()),
                        "block {i}, gain {gain}, volume {volume}"
                    );
                }
            }
        }
    }
}
