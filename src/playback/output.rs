//! Shared transport controls and the single output device's mix order.
//! Only the callback touches the working mixers. The thread loading the
//! next song drops retired buffers and reclaims their decoder handles.
use super::{AudioReader, Effect, Guide, Mixer, Stream, Transport, synth, types::Preparation};
use crate::settings::{effect_volume, music_volume};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

struct Song {
    time: Arc<Transport>,
    mixer: Mixer,
}

pub struct Ticket(Arc<Transport>);

impl Ticket {
    pub fn expired(&self) -> bool {
        // Each decoder set holds exactly one ticket. While a song is
        // pending, playing or retired, its mixer holds a second reference.
        Arc::strong_count(&self.0) == 1
    }
    pub fn prepare(&self, stream: &Stream, name: &str) -> Preparation {
        self.0.prepare_track(stream, name)
    }
}

enum Source {
    Buffered(Stream),
    File(AudioReader),
}

impl Source {
    fn stream(&self) -> &Stream {
        match self {
            Self::Buffered(stream) => stream,
            Self::File(reader) => reader.samples(),
        }
    }
}

struct Sample {
    name: String,
    source: Source,
    effect: Effect,
}

enum Command {
    Mix(crate::sing::Stream),
    Fade(String, f64),
    Bend(String, f64),
    FadeOut(f64),
    Trigger(String),
}

#[derive(Default)]
struct Controls {
    pending: Option<Song>,
    playing: Vec<Arc<Transport>>,
    retired: Vec<Song>,
    // Empty storage for the callback to use when a new crossfade would
    // outgrow the renderer. The producer owns any replaced allocation.
    staging: Vec<Song>,
    commands: Vec<Command>,
    completed: Vec<Command>,
    has_triggers: bool,
}

#[derive(Default)]
struct Renderer {
    playing: Vec<Song>,
    phase: f64,
}

struct Synth {
    notes: Vec<Guide>,
    ordered: bool,
    rate: f64,
}

impl Synth {
    fn new(notes: Vec<Guide>, rate: f64) -> Self {
        // Preserve the first matching syllable in overlapping or malformed
        // tracks, including the original treatment of unordered floats.
        let ordered = notes.is_sorted_by(|left, right| left.end <= right.end);
        Self {
            notes,
            ordered,
            rate,
        }
    }

    fn mix(&self, output: &mut [f32], position: f64, phase: &mut f64) {
        let first = if self.ordered {
            self.notes.partition_point(|n| n.end < position)
        } else {
            0
        };
        synth(output, &self.notes[first..], position, phase, self.rate);
    }
}

#[derive(Default)]
pub struct Output {
    pub(super) monitors: super::callback::Monitors,
    preload: Mutex<super::Queue>,
    generator: Mutex<super::separation::Generator>,
    work_pending: AtomicBool,
    controls: Arc<Mutex<Controls>>,
    renderer: Mutex<Renderer>,
    samples: Mutex<Vec<Sample>>,
    // Only the callback starts or advances effects, under the bank lock.
    // Removing a playing sample can leave one redundant check next block.
    active_samples: AtomicBool,
    guide: Mutex<Option<Synth>>,
    paused: AtomicBool,
    block_size: AtomicUsize,
}

pub fn output() -> Box<Output> {
    Box::default()
}

impl Output {
    pub(crate) fn play_music(&self, song: Box<super::Music>) {
        self.preload
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .enqueue(self, song);
    }

    pub fn begin_block(&self, output: &mut [f32]) -> bool {
        // PortAudio may vary the block size. Remember the high-water mark
        // from priming and playback, even while the menu is silent.
        if output.len() > self.block_size.load(Ordering::Relaxed) {
            self.block_size.fetch_max(output.len(), Ordering::Relaxed);
        }
        if self.work_pending.load(Ordering::Acquire)
            && let Ok(mut queue) = self.preload.try_lock()
        {
            queue.update(self);
        }
        self.music(output)
    }

    fn controls(&self) -> MutexGuard<'_, Controls> {
        self.controls.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Publish and clear this flag under the controls lock. A callback
    // racing a writer skips the busy lock and retries on the next block.
    fn pending_controls(&self) -> MutexGuard<'_, Controls> {
        let mut controls = self.controls();
        if !controls.completed.is_empty() {
            // Reclaim command strings and shared stream names on the producer.
            debug_assert!(controls.commands.is_empty());
            controls.commands = std::mem::take(&mut controls.completed);
            controls.commands.clear();
        }
        self.work_pending.store(true, Ordering::Release);
        controls
    }

    pub fn enqueue(&self, time: Transport, mut mixer: Mixer) -> Ticket {
        // The producer can allocate before taking the controls lock.
        // Mixer::render can still grow for a larger block on a later call.
        mixer.prepare_buffer(self.block_size.load(Ordering::Relaxed));
        let time = Arc::new(time);
        let mut controls = self.pending_controls();
        controls.commands.clear();
        controls.has_triggers = false;
        controls.retired.clear();
        let slots = controls.playing.len() + 1;
        if slots > controls.playing.capacity() {
            controls.playing.reserve(1);
            let capacity = controls.playing.capacity();
            controls.staging.reserve(capacity);
        }
        controls.retired.reserve(slots);
        controls.pending = Some(Song {
            time: Arc::clone(&time),
            mixer,
        });
        Ticket(time)
    }

    pub(crate) fn position_reader(&self) -> impl Fn() -> (f64, f64) + Send + use<> {
        let controls = Arc::clone(&self.controls);
        move || {
            current(&controls, |transport| {
                let (now, start) = transport.scoring_position();
                let gap = transport.gap.seconds();
                (now - gap, start - gap)
            })
            .unwrap_or((f64::NAN, 0.))
        }
    }

    // Sample one transport so a preview or a seek cannot be charged to
    // the queued singer while a new track is starting.
    pub(crate) fn stage_progress(&self) -> Option<(f64, f64, f64)> {
        current(&self.controls, |transport| {
            let (time, seek) = transport.scoring_position();
            (!transport.preview()).then(|| (time, seek, transport.duration()))
        })
        .flatten()
    }

    pub fn position(&self) -> f64 {
        current(&self.controls, Transport::position).unwrap_or(f64::NAN)
    }
    pub(crate) fn chart_position(&self) -> f64 {
        current(&self.controls, Transport::chart_position).unwrap_or(f64::NAN)
    }

    pub fn duration(&self) -> f64 {
        current(&self.controls, Transport::duration).unwrap_or(f64::NAN)
    }
    pub fn playing(&self) -> bool {
        let controls = self.controls();
        controls.pending.is_some() || !controls.playing.is_empty()
    }

    // Check both values on the same transport, even across a callback
    // switching from a pending preview to the next song.
    pub fn ended(&self) -> bool {
        let controls = self.controls();
        controls.pending.is_none()
            && controls
                .playing
                .first()
                .is_none_or(|t| t.position() > t.duration())
    }

    pub fn pause(&self, state: bool) {
        self.paused.store(state, Ordering::Release);
    }
    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    /// Resume at this song time in seconds, including any preloading song.
    pub fn seek_to(&self, seconds: f64) {
        let controls = self.controls();
        if let Some(song) = &controls.pending {
            song.time.seek(seconds);
        }
        for time in &controls.playing {
            time.seek(seconds);
        }
        self.pause(false);
    }

    /// Skip forward or backward and resume. Only playing songs have a clock.
    pub fn skip_by(&self, seconds: f64) {
        let controls = self.controls();
        for time in &controls.playing {
            time.skip(seconds);
        }
        self.pause(false);
    }

    #[cfg(test)]
    pub(crate) fn pending_mixes_discovered(&self) -> bool {
        self.controls()
            .pending
            .as_ref()
            .and_then(|song| song.time.alternates.as_ref())
            .is_some_and(|mixes| mixes.discovered())
    }

    pub(crate) fn generate_off_vocal(&self, chart: &crate::library::types::Chart) -> String {
        self.generator
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .start(chart)
    }

    pub(crate) fn off_vocal_notice(&self) -> Option<(&'static str, bool)> {
        let (backing, result) = self.generator.try_lock().ok()?.finished()?;
        let Some(result) = result else {
            return Some(("Off-vocal generation failed. See log for details.", false));
        };
        let controls = self.controls();
        let current = controls
            .pending
            .as_ref()
            .map(|song| &song.time)
            .or_else(|| controls.playing.first());
        let active = current
            .and_then(|time| time.alternates.as_ref())
            .is_some_and(|mixes| mixes.generated(&backing, result.path));
        drop(controls);
        let message = if active {
            "Off-vocal audio ready (Ctrl+B)"
        } else {
            "Off-vocal audio ready"
        };
        match result.chart {
            Ok(created) => Some((message, created)),
            Err(error) => {
                use crate::logging::{
                    record_message,
                    types::{Level, System},
                };
                record_message(
                    System::Audio,
                    Level::Warning,
                    format!("Off-vocal chart failed: {error}"),
                );
                Some((
                    "Off-vocal audio ready, but could not create the song file.",
                    false,
                ))
            }
        }
    }

    pub(crate) fn cycle_audio(&self) -> Option<String> {
        let controls = self.controls();
        let time = controls
            .pending
            .as_ref()
            .map(|song| &song.time)
            .or_else(|| controls.playing.first())?;
        time.cycle_audio()
    }

    pub fn toggle_center(&self) {
        for time in &self.controls().playing {
            time.toggle_center();
        }
    }
    pub fn mix_stage(
        &self,
        stage: &mut crate::sing::Stage,
        chart: &crate::library::types::Chart,
        mute: bool,
    ) {
        self.apply_mix(stage.plan_mix(chart, mute));
    }

    pub(crate) fn apply_mix(&self, streams: &[crate::sing::Stream]) {
        if !streams.is_empty() {
            self.pending_controls()
                .commands
                .extend(streams.iter().cloned().map(Command::Mix));
        }
    }

    pub fn track_level(&self, track: String, level: f64) {
        self.pending_controls()
            .commands
            .push(Command::Fade(track, level));
    }
    pub fn pitch_bend(&self, track: String, pitch: f64) {
        self.pending_controls()
            .commands
            .push(Command::Bend(track, pitch));
    }
    pub fn fade_out(&self, rate: f64, duration: f64) {
        self.pending_controls()
            .commands
            .push(Command::FadeOut(1.0 / rate / duration));
    }
    pub fn trigger(&self, name: String) {
        let mut controls = self.pending_controls();
        controls.commands.push(Command::Trigger(name));
        controls.has_triggers = true;
    }

    pub fn add_sample(&self, name: String, stream: &Stream) {
        self.insert_sample(name, Source::Buffered(stream.clone()));
    }

    pub(super) fn insert_effect(&self, name: String, reader: AudioReader) {
        self.insert_sample(name, Source::File(reader));
    }

    fn insert_sample(&self, name: String, source: Source) {
        let mut samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        if samples.iter().any(|s| s.name == name) {
            return;
        }
        samples.push(Sample {
            name,
            source,
            effect: Effect::default(),
        });
    }

    pub fn remove_sample(&self, name: &str) {
        let removed = {
            let mut samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
            samples
                .iter()
                .position(|s| s.name == name)
                .map(|i| samples.remove(i))
        };
        // A file can have a decoder asleep at EOF. Join it only after
        // releasing the bank so the device can keep mixing other effects.
        drop(removed);
    }

    pub fn stop_synth(&self) {
        self.guide.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
    /// Return whether the singer layouts must discard their forward cursors.
    pub fn playback_shortcut(
        &self,
        chart: &crate::library::types::Chart,
        key: crate::sing::types::Shortcut,
        rate: f64,
    ) -> bool {
        use crate::{
            charts::{Seek, parts::LEAD},
            logging::{
                self,
                types::{Level, System},
            },
            sing::types::Shortcut,
        };
        match key {
            Shortcut::Synth => self.toggle_voice(&chart.vocals.named(LEAD).line.notes, rate),
            Shortcut::Home => self.seek_to(0.),
            Shortcut::Forward | Shortcut::Backward => {
                let (position, gap) = current(&self.controls, |t| (t.position(), t.gap.seconds()))
                    .unwrap_or((f64::NAN, 0.));
                match chart
                    .timeline
                    .seek(position - gap, key == Shortcut::Forward)
                {
                    Seek::Relative(offset) => self.skip_by(offset),
                    Seek::Section(section) => {
                        self.seek_to((section.begin + gap).max(0.));
                        logging::record(
                            System::Dancing,
                            Level::Info,
                            format!("Section={}", section.name).as_bytes(),
                        );
                    }
                }
            }
            _ => {}
        }
        matches!(key, Shortcut::Home | Shortcut::Backward)
    }

    fn toggle_voice(&self, syllables: &[crate::charts::types::SungNote], rate: f64) {
        self.toggle_guide(rate, || {
            syllables
                .iter()
                .map(|n| Guide {
                    begin: n.begin,
                    end: n.end,
                    note: n.pitch,
                    sleep: n.kind == b'-',
                })
                .collect()
        });
    }

    pub fn toggle_synth(&self, notes: Vec<Guide>, rate: f64) {
        self.toggle_guide(rate, || notes);
    }

    fn toggle_guide(&self, rate: f64, notes: impl FnOnce() -> Vec<Guide>) {
        // Switching off never copies the chart. The callback uses try_lock
        // and can continue without a guide while a new one is prepared.
        let mut guide = self.guide.lock().unwrap_or_else(|e| e.into_inner());
        if guide.take().is_none() {
            *guide = Some(Synth::new(notes(), rate));
        }
    }

    /// Called by the device after checking the pending decoder buffers.
    /// If controls are busy, leave the entire command batch for the next block.
    pub fn update(&self, ready: bool) -> bool {
        let (Ok(mut render), Ok(mut controls)) =
            (self.renderer.try_lock(), self.controls.try_lock())
        else {
            return false;
        };
        let mut started = false;
        if ready && let Some(song) = controls.pending.take() {
            if let Some(old) = render.playing.first_mut() {
                old.mixer.crossfade(&song.mixer);
            }
            controls.playing.insert(0, Arc::clone(&song.time));
            if render.playing.len() == render.playing.capacity() {
                // Both lists grow together, even across pending replacements.
                // Keep newest first and leave the old allocation for reuse.
                debug_assert!(controls.staging.capacity() > render.playing.len());
                std::mem::swap(&mut render.playing, &mut controls.staging);
                render.playing.push(song);
                render.playing.append(&mut controls.staging);
            } else {
                render.playing.insert(0, song);
            }
            started = true;
        }

        // A busy effects bank defers the whole batch. Don't scan or lock it
        // for the common case of just instrument levels and pitch bends.
        let mut samples = if controls.has_triggers {
            let Ok(samples) = self.samples.try_lock() else {
                return started;
            };
            controls.has_triggers = false;
            Some(samples)
        } else {
            None
        };
        for command in &controls.commands {
            match (command, render.playing.first_mut()) {
                (Command::Trigger(name), _) => {
                    if let Some(sample) = samples
                        .as_mut()
                        .and_then(|list| list.iter_mut().find(|s| s.name == *name))
                    {
                        sample.effect.trigger();
                        self.active_samples.store(true, Ordering::Relaxed);
                    }
                }
                (Command::Mix(stream), Some(song)) => {
                    song.mixer
                        .mix_track(&stream.name, stream.volume, Some(stream.bend));
                }
                (Command::Fade(track, level), Some(song)) => song.mixer.track_level(track, *level),
                (Command::Bend(track, pitch), Some(song)) => song.mixer.pitch_bend(track, *pitch),
                (Command::FadeOut(speed), Some(song)) => song.mixer.fade_out(*speed),
                (_, None) => (),
            }
        }
        if !controls.commands.is_empty() {
            debug_assert!(controls.completed.is_empty());
            controls.completed = std::mem::take(&mut controls.commands);
        }
        self.work_pending
            .store(controls.pending.is_some(), Ordering::Release);
        started
    }

    /// Start a block. Microphone pass-through runs between music and effects.
    pub fn music(&self, output: &mut [f32]) -> bool {
        output.fill(0.0);
        if self.paused() {
            return false;
        }
        let Ok(mut render) = self.renderer.try_lock() else {
            return false;
        };
        let mut index = 0;
        while index < render.playing.len() {
            let song = &mut render.playing[index];
            if !song
                .mixer
                .render(&song.time, output, music_volume(song.time.preview()))
                && let Ok(mut controls) = self.controls.try_lock()
            {
                controls.playing.remove(index);
                controls.retired.push(render.playing.remove(index));
            } else {
                index += 1;
            }
        }
        true
    }

    pub fn finish_block(&self, output: &mut [f32]) {
        if self.active_samples.load(Ordering::Relaxed)
            && let Ok(mut samples) = self.samples.try_lock()
        {
            let volume = effect_volume();
            let mut active = false;
            for sample in samples.iter_mut() {
                sample
                    .effect
                    .render_effect(sample.source.stream(), output, volume);
                active |= sample.effect.active();
            }
            if !active {
                self.active_samples.store(false, Ordering::Relaxed);
            }
        }
        if let Ok(guide) = self.guide.try_lock()
            && let Some(guide) = guide.as_ref()
            && let Ok(mut render) = self.renderer.try_lock()
            && let Some(song) = render.playing.first()
        {
            guide.mix(output, song.time.chart_position(), &mut render.phase);
        }
    }
}

fn current<T>(controls: &Mutex<Controls>, read: fn(&Transport) -> T) -> Option<T> {
    let controls = controls.lock().unwrap_or_else(|e| e.into_inner());
    if controls.pending.is_some() {
        return None;
    }
    controls.playing.first().map(|time| read(time))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        charts::{
            parts::{BOTH, LEAD},
            types::SungNote,
            vocal_part,
        },
        library::empty_chart,
        sing::types::Shortcut,
    };

    #[test]
    fn song_gap_section_seek_targets_the_corrected_media_time() {
        use crate::playback::{mixer, transport};
        let bus = output();
        let clock = transport(48000, false, false);
        clock.gap.set_ms(250);
        let _song = bus.enqueue(clock, mixer(48000, 0.));
        assert!(bus.update(true));
        let mut chart = empty_chart(0);
        chart.timeline.sections.push(crate::charts::types::Section {
            begin: 0.,
            name: "Intro".into(),
        });
        bus.playback_shortcut(&chart, Shortcut::Forward, 48000.);
        assert_eq!(bus.stage_progress().unwrap().1, 0.25);
        assert_eq!(bus.position_reader()().1, 0.);
        let _next = bus.enqueue(transport(48000, false, false), mixer(48000, 0.));
        assert!(bus.update(true));
        assert_eq!(bus.chart_position(), 0.);
    }

    #[test]
    fn forward_seek_leaves_skipped_vocals_silent_and_resumes_scoring_at_the_target() {
        use crate::playback::{mixer, stream, transport};
        use crate::vocals::{
            Session,
            types::{Note, Reading, Updates},
        };

        let bus = output();
        let mut clock = transport(48000, false, false);
        let mut mix = mixer(48000, 0.);
        let mut samples = stream(64, 48000);
        samples.configure(10., 1.);
        mix.attach(&mut clock, "background".into(), &samples);
        let _song = bus.enqueue(clock, mix);
        assert!(bus.update(true));
        let position = bus.position_reader();
        let mut session = Session::default();
        let note = |begin, end| Note {
            begin,
            end,
            pitch: 69.,
            kind: b':',
        };
        session.add(vec![note(0., 5.), note(5., 6.)], 1. / 6., 6.);
        let hit = Reading {
            detected: true,
            pitch: 69.,
            frequency: 440.,
            db: -10.,
        };

        bus.playback_shortcut(&empty_chart(0), Shortcut::Forward, 48000.);
        bus.music(&mut [0.; 16]);
        let (now, start) = position();
        assert!((5.0..5.01).contains(&now));
        for _ in 0..600 {
            session.record_from(&[hit], 1, start);
        }
        let mut updates = Updates::default();
        session.receive(&mut updates);
        assert_eq!(updates.frames[499].feedback.score, 0.);
        assert!(updates.frames[..500].iter().all(|f| f.frequency.is_nan()));
        assert!((updates.frames[599].feedback.score - 1. / 6.).abs() < 1e-12);
        let stars: Vec<_> = updates
            .lights
            .iter()
            .filter(|l| l.star)
            .map(|l| l.index)
            .collect();
        assert_eq!(stars, [1]);
    }

    #[test]
    fn busy_effects_defer_an_entire_trigger_batch_until_retry_or_song_change() {
        use crate::playback::{mixer, transport};
        let bus = output();
        let held = bus.samples.lock().unwrap();
        bus.track_level("guitar".into(), 0.5);
        bus.update(false);
        assert!(bus.controls().commands.is_empty());
        bus.trigger("kick".into());
        bus.track_level("guitar".into(), 0.);
        bus.update(false);
        bus.update(false);
        assert_eq!(bus.controls().commands.len(), 2);
        drop(held);
        bus.update(false);
        assert!(bus.controls().commands.is_empty());
        assert!(!bus.controls().has_triggers);

        bus.trigger("kick".into());
        let _song = bus.enqueue(transport(48000, false, false), mixer(48000, 0.1));
        assert!(!bus.controls().has_triggers);
        assert!(bus.controls().commands.is_empty());
    }

    #[test]
    fn block_retries_busy_commands_and_unready_songs_until_idle() {
        use crate::playback::{mixer, transport};
        let bus = output();
        let pending = || bus.work_pending.load(Ordering::Acquire);
        let mut block = [0.; 64];
        assert!(!pending());
        let bank = bus.samples.lock().unwrap();
        bus.trigger("kick".into());
        bus.fade_out(48000., 1.);
        bus.begin_block(&mut block);
        assert!(pending());
        assert_eq!(bus.controls().commands.len(), 2);
        drop(bank);
        bus.begin_block(&mut block);
        assert!(bus.controls().commands.is_empty());
        assert!(!pending());

        let _song = bus.enqueue(transport(48000, false, false), mixer(48000, 0.1));
        bus.track_level("guitar".into(), 0.5);
        bus.begin_block(&mut block);
        assert!(bus.controls().commands.is_empty());
        assert!(pending());
        assert!(bus.update(true));
        assert!(!pending());
        bus.pitch_bend("guitar".into(), 1.);
        assert!(pending());
        bus.update(false);
        assert!(!pending());
    }

    #[test]
    fn applied_mix_releases_stream_names_on_the_next_producer_command() {
        let bus = output();
        let name: Arc<str> = "guitar".into();
        bus.apply_mix(&[crate::sing::Stream {
            name: Arc::clone(&name),
            volume: 0.7,
            bend: 0.,
        }]);
        bus.update(false);
        bus.update(false);
        assert_eq!(Arc::strong_count(&name), 2);
        bus.track_level("bass".into(), 1.);
        assert_eq!(Arc::strong_count(&name), 1);
    }

    #[test]
    fn song_switch_reserves_audio_storage_before_the_callback() {
        use crate::playback::{mixer, transport};
        let bus = output();
        bus.begin_block(&mut [0.; 1024]);
        bus.begin_block(&mut [0.; 256]);
        for n in 1..=17 {
            let _ticket = bus.enqueue(transport(48000, false, false), mixer(48000, 0.1));
            let storage = {
                let state = bus.controls();
                assert!(state.pending.as_ref().unwrap().mixer.buffer_size() >= 1024);
                assert!(state.playing.capacity() >= n);
                assert!(state.retired.capacity() >= n);
                let renderer = bus.renderer.lock().unwrap();
                let next = if renderer.playing.capacity() >= n {
                    &renderer.playing
                } else {
                    &state.staging
                };
                assert!(next.capacity() >= n);
                next.as_ptr()
            };
            assert!(bus.update(true));
            let state = bus.controls();
            let renderer = bus.renderer.lock().unwrap();
            assert_eq!(renderer.playing.as_ptr(), storage);
            assert!(state.staging.is_empty());
            assert_eq!(renderer.playing.len(), n);
            for (song, time) in renderer.playing.iter().zip(&state.playing) {
                assert!(Arc::ptr_eq(&song.time, time));
            }
        }
        // An unexpectedly large host block still renders and informs the next load.
        bus.begin_block(&mut [0.; 4096]);
        let _ticket = bus.enqueue(transport(48000, true, false), mixer(48000, 0.1));
        assert!(bus.controls().pending.as_ref().unwrap().mixer.buffer_size() >= 4096);
    }

    #[test]
    fn guide_matches_the_linear_mix_after_seeks_ties_rests_and_unordered_ends() {
        for ends in [
            [0., 1., 1., 2., 4.],
            [2., 1., 1., 0., 4.],
            [0., f64::NAN, 1., 2., 4.],
        ] {
            let guide = Synth::new(
                ends.into_iter()
                    .enumerate()
                    .map(|(i, end)| Guide {
                        begin: end - 1.,
                        end,
                        note: (i * 3) as f32,
                        sleep: i == 2,
                    })
                    .collect(),
                48000.,
            );
            let mut first = 0.125;
            let mut second = first;
            for position in [-1., 0., 0.25, 1., 1.5, 5., 1., 3., 2., f64::NAN] {
                let mut expected = [0.25; 17];
                let mut actual = expected;
                synth(
                    &mut expected,
                    &guide.notes,
                    position,
                    &mut first,
                    guide.rate,
                );
                guide.mix(&mut actual, position, &mut second);
                assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
                assert_eq!(first.to_bits(), second.to_bits());
            }
        }
    }

    #[test]
    fn effects_stay_active_until_the_last_sound_stops_even_when_the_bank_is_busy() {
        let bus = output();
        let mut hit = crate::playback::stream(64, 4);
        hit.configure(1., 1.);
        hit.write(&[1200; 8], 0);
        bus.add_sample("short".into(), &hit);
        let mut longer = crate::playback::stream(64, 4);
        longer.configure(2., 1.);
        longer.write(&[1200; 16], 0);
        bus.add_sample("long".into(), &longer);
        for name in ["long", "short"] {
            bus.trigger(name.into());
        }
        bus.update(false);
        let held = bus.samples.lock().unwrap();
        bus.finish_block(&mut [0.; 4]);
        drop(held);
        for active in [true, true, true, false] {
            bus.finish_block(&mut [0.; 4]);
            assert_eq!(bus.active_samples.load(Ordering::Relaxed), active);
        }
    }

    #[test]
    fn guide_shortcut_always_plays_the_lead_even_with_a_combined_track() {
        let bus = output();
        let mut chart = empty_chart(0);
        for (id, pitch) in [(BOTH, 13.), (LEAD, 7.)] {
            let mut voice = vocal_part(id, id);
            voice.line.notes = vec![
                SungNote {
                    begin: 2.,
                    end: 4.,
                    pitch,
                    ..Default::default()
                },
                SungNote {
                    begin: 4.,
                    end: 5.,
                    kind: b'-',
                    ..Default::default()
                },
            ];
            chart.vocals.insert(voice);
        }
        assert!(!bus.playback_shortcut(&chart, Shortcut::Synth, 48000.));
        {
            let lock = bus.guide.lock().unwrap();
            let guide = lock.as_ref().unwrap();
            assert_eq!(guide.rate, 48000.);
            assert_eq!(guide.notes.len(), 2);
            let note = &guide.notes[0];
            assert_eq!((note.begin, note.end, note.note), (2., 4., 7.));
            assert!(guide.notes[1].sleep);
        }
        assert!(!bus.playback_shortcut(&chart, Shortcut::Synth, 48000.));
        assert!(bus.guide.lock().unwrap().is_none());
    }
}
