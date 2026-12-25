//! Automatic browsing and the shared browser/playlist cover policy.
use super::{
    Browser, Screen,
    types::{Background, Carousel, CoverArt, Preview, SongAccess},
};
use crate::{
    animation::Animation,
    charts::types::Format,
    library::types::{Chart, Music},
};

#[derive(Default)]
pub(super) struct Cue {
    failed: bool,
    seconds: f64,
    beats: Option<crate::playback::Preview>,
}

pub(super) struct Timers {
    background: Animation,
    pub(super) idle: Animation,
}

impl Default for Timers {
    fn default() -> Self {
        Self {
            background: Animation::timer(),
            idle: Animation::timer(),
        }
    }
}

pub(crate) fn poll_library(idle: f64) -> bool {
    idle >= 0.3
}

pub(super) enum PreviewChange {
    Keep,
    Silence,
    Play(crate::library::Song),
}

impl Browser {
    /// Wait for navigation to settle before refreshing the list. An exhausted
    /// decoder must restart even when wrapping to the same song. A timeout
    /// can keep the current decoder if the next entry shares all its stems.
    pub(super) fn preview(
        &mut self,
        picker: &mut Screen,
        access: &SongAccess<'_>,
        output: &crate::playback::Output,
    ) -> Result<PreviewChange, String> {
        // The first selection should respond to input immediately. Keep
        // the normal debounce for preview audio and subsequent re-sorts.
        let ready = picker.ready();
        if ready || self.awaiting_songs() {
            self.update(access)?;
        }
        if !ready {
            return Ok(PreviewChange::Keep);
        }
        let action = if picker.preview_due(output.paused()) {
            picker.step_preview(output.ended())
        } else {
            Preview::Keep
        };
        if action != Preview::Keep {
            self.navigate(1, true);
        }
        let selected = self.selection();
        let selected_chart = selected.map(crate::library::Song::read);
        let chart = selected_chart.as_deref();
        let silence = Music::default();
        if !picker.select_preview(action, chart.map_or(&silence, |chart| &chart.music)) {
            return Ok(PreviewChange::Keep);
        }
        Ok(match selected {
            Some(song) => PreviewChange::Play(song.clone()),
            None => PreviewChange::Silence,
        })
    }
}

impl Screen {
    /// Keep a snapshot of the header. Loading a controller chart to find
    /// its beats can discover extra tracks after the selection was made.
    fn select_preview(&mut self, action: Preview, files: &Music) -> bool {
        if action != Preview::Restart && self.playing.same_files(files) {
            return false;
        }
        self.cue = Cue::default();
        self.playing.clone_from(files);
        true
    }

    pub fn playing(&self) -> &Music {
        &self.playing
    }

    pub(super) fn enter_jukebox(&mut self) {
        self.close_menu();
        self.jukebox = true;
        // Reopen the current selection at zero even if its files match.
        // Reset the timer so EOF from the old preview cannot skip the song.
        self.timers.idle.restart(0.);
        self.stop_preview();
    }

    pub(crate) fn stop_preview(&mut self) {
        self.cue = Cue::default();
        self.playing.stems.clear();
    }

    fn requires_duration(&self, chart: &Chart) -> bool {
        !self.jukebox && chart.needs_preview_duration()
    }

    fn begin_preview(&mut self, chart: &mut Chart, duration: f64) {
        self.cue = Cue::default();
        if self.jukebox {
            return;
        }
        let seconds = chart.timeline.preview_start(chart.format == Format::Ini, duration);
        self.cue.seconds = seconds;
        if seconds > 0. && !chart.has_controllers() {
            self.cue.beats = Some(crate::playback::preview_beats(
                seconds,
                !chart.timeline.beats.is_empty(),
            ));
        }
    }

    pub(super) fn has_pending_beats(&self) -> bool {
        self.cue
            .beats
            .as_ref()
            .is_some_and(crate::playback::Preview::has_pending)
    }

    /// The browser pins the original song until the next preview is selected.
    /// A late result from a replaced detector stays in its own queue.
    pub(crate) fn collect_beats(&self, chart: &mut Chart) {
        if let Some(beats) = &self.cue.beats {
            chart.timeline.append_beats(beats.take_beats());
        }
    }

    pub(crate) fn play_preview(
        &mut self,
        chart: &mut Chart,
        output: &crate::playback::Output,
        suppress: bool,
    ) -> std::io::Result<()> {
        let rate = crate::playback::MIX_RATE;
        let song = crate::playback::read_music(
            &self.playing,
            rate,
            crate::playback::PlaybackMode::Preview,
            suppress,
            1.,
            0.,
        );
        // Loading notes may have changed the backing file since select_preview
        // saved the header. Reuse the decoder only for the same file. On an
        // open error still cache the original fallback cue for the next visit.
        let duration = if self.requires_duration(chart) {
            let opened = song
                .as_ref()
                .ok()
                .filter(|_| self.playing.backing_audio() == chart.music.backing_audio())
                .and_then(|music| music.backing_duration());
            chart.resolve_duration(opened)
        } else {
            chart.cached_duration()
        };
        self.begin_preview(chart, duration);
        self.cue.failed = song.is_err();
        let mut song = song?;
        song.cue(self.cue.seconds);
        if let Some(beats) = &self.cue.beats {
            song.analyze_preview(beats, rate);
        }
        output.play_music(song);
        Ok(())
    }

    /// The audio clock is shared with the mixer. Read it only for the
    /// active cover when the chart supplies beat or instrument timing.
    pub(crate) fn follow_beats(&self, chart: &Chart, layout: &mut Carousel) -> bool {
        layout.controllers = false;
        layout.quarter = 0.;
        if !self.playing.same_files(&chart.music) {
            return false;
        }
        layout.controllers = chart.has_controllers();
        if layout.controllers || !chart.timeline.beats.is_empty() {
            return true;
        }
        if let Some(tempo) = chart.timeline.tempos.first() {
            layout.quarter = tempo.step;
        }
        false
    }

    pub fn ready(&self) -> bool {
        poll_library(self.timers.idle.get())
    }

    pub fn backdrop(&self, width: f32, aspect: f32) -> Background {
        background(width, aspect, self.timers.background.get())
    }

    // Avoid locking the transport while paused or during navigation.
    fn preview_due(&self, paused: bool) -> bool {
        !paused && self.timers.idle.get() > 1.0
    }

    fn step_preview(&mut self, ended: bool) -> Preview {
        let idle = &mut self.timers.idle;
        let action = if ended && !self.cue.failed {
            Preview::Restart
        } else if (self.jukebox && self.cue.failed && idle.get() > 3.0) || (!self.jukebox && idle.get() > 35.0) {
            // Advance respects the file cache, even when a broken song
            // wraps around to itself. Restart would reopen it every time.
            Preview::Advance
        } else {
            return Preview::Keep;
        };
        idle.restart(0.0);
        action
    }
}

pub fn background(width: f32, aspect: f32, clock: f64) -> Background {
    let zoom = width > 512.0 && aspect > 1.1;
    let x = 0.05 * clock;
    Background {
        zoom,
        scale: if zoom { (clock.sin() * 0.15 + 1.15) as f32 } else { 1.0 },
        left: x as f32,
        right: (x + 5.0) as f32,
    }
}

pub fn cover_art(chart: &Chart) -> CoverArt {
    if !chart.cover.bytes.is_empty() {
        CoverArt::Cover
    } else if !chart.background.bytes.is_empty() {
        CoverArt::Background
    } else if !chart.dance.tracks.is_empty() {
        CoverArt::Dance
    } else if chart.band.has("Drums") {
        CoverArt::Band
    } else if !chart.band.parts.is_empty() {
        CoverArt::Instrument
    } else {
        CoverArt::Singing
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        animation::WALL,
        browser::{
            screen,
            types::{Carousel, Preview},
        },
        input::types::{NavButton, NavMenu},
    };

    #[test]
    fn preview_waits_for_navigation_and_distinguishes_timeout_from_eof() {
        WALL.set(0);
        let mut picker = screen();
        WALL.set(299_000_000);
        assert!(!picker.ready());
        WALL.set(300_000_000);
        assert!(picker.ready());
        WALL.set(1_000_000_000);
        assert!(!picker.preview_due(false));
        for second in 2..=35 {
            WALL.set(second * 1_000_000_000);
            assert!(picker.ready());
            assert!(picker.preview_due(false));
            assert_eq!(picker.step_preview(false), Preview::Keep);
        }
        WALL.set(35_100_000_000);
        assert!(!picker.preview_due(true));
        assert!(picker.preview_due(false));
        assert_eq!(picker.step_preview(false), Preview::Advance);
        assert!(!picker.ready());
        picker.jukebox = true;
        for second in 36..=81 {
            WALL.set(second * 1_000_000_000);
            picker.ready();
        }
        assert!(picker.preview_due(false));
        assert_eq!(picker.step_preview(false), Preview::Keep);
        assert_eq!(picker.step_preview(true), Preview::Restart);
        assert!(!picker.ready());
    }

    #[test]
    fn first_song_is_selectable_without_waiting_for_preview_audio() {
        use super::{PreviewChange, SongAccess};
        WALL.set(0);
        let mut picker = screen();
        let mut browser = crate::browser::new_browser(0);
        let store = crate::library::store();
        let book = crate::scores::Book::new("unused");
        let access = SongAccess {
            store: &store,
            book: &book,
        };
        let output = crate::playback::output();
        let mut chart = crate::library::empty_chart(0);
        chart.music.set_track("background", b"track.ogg");
        let song = crate::library::Song::new(chart);
        store.publish(1, song.clone());
        assert!(matches!(
            browser.preview(&mut picker, &access, &output).unwrap(),
            PreviewChange::Keep
        ));
        assert_eq!(browser.selection(), Some(&song));
        WALL.set(301_000_000);
        assert!(matches!(browser.preview(&mut picker, &access, &output).unwrap(), PreviewChange::Play(s) if s == song));
    }

    #[test]
    fn failed_preview_does_not_restart_the_decoder_every_second() {
        let mut picker = screen();
        let mut chart = crate::library::empty_chart(0);
        chart.music.set_track("MAIN", b"bad\0path.ogg");
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        let output = crate::playback::output();
        assert!(picker.play_preview(&mut chart, &output, false).is_err());
        assert_ne!(picker.step_preview(true), Preview::Restart);
        picker.stop_preview();
        assert_eq!(picker.step_preview(true), Preview::Restart);
    }

    #[test]
    fn jukebox_moves_past_a_failed_preview_without_reopening_the_same_files() {
        WALL.set(0);
        let mut picker = screen();
        picker.jukebox = true;
        let mut chart = crate::library::empty_chart(0);
        chart.music.set_track("MAIN", b"bad\0path.ogg");
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        let output = crate::playback::output();
        assert!(picker.play_preview(&mut chart, &output, false).is_err());
        assert_eq!(picker.step_preview(true), Preview::Keep);
        WALL.set(4_000_000_000);
        assert!(picker.preview_due(false));
        let action = picker.step_preview(true);
        assert_eq!(action, Preview::Advance);
        assert!(!picker.preview_due(false));
        assert!(!picker.select_preview(action, &chart.music));
        chart.music.set_track("MAIN", b"next.ogg");
        assert!(picker.select_preview(action, &chart.music));
        assert_eq!(picker.step_preview(true), Preview::Restart);
    }

    #[test]
    fn navigation_resets_cover_pulse_but_background_keeps_scrolling() {
        WALL.set(0);
        let mut picker = screen();
        WALL.set(3_000_000_000);
        assert!(picker.ready());
        let layout = || Carousel {
            total: 1,
            ..Default::default()
        };
        let covers = picker.carousel(layout(), &[]);
        assert_eq!(covers.entries[0].brightness, 2.0);
        assert_eq!(covers.queue_brightness, 1.0);
        assert_eq!(picker.backdrop(512.0, 1.0).left, 0.15);
        picker.handle(NavButton::None, NavMenu::BNext, Default::default());
        assert!(!picker.ready());
        assert_eq!(picker.carousel(layout(), &[]).queue_brightness, 1.0);
        WALL.set(4_000_000_000);
        assert_eq!(picker.carousel(layout(), &[]).queue_brightness, 2.0);
        assert_eq!(picker.backdrop(512.0, 1.0).left, 0.2);
    }
}

/// Stable indices for the renderer's textures. Both the playlist and
/// browser keep a separate cache, with the original screen lifetimes.
#[derive(Default)]
pub struct Artwork {
    files: std::collections::HashMap<std::path::PathBuf, usize>,
}

pub fn artwork() -> Box<Artwork> {
    Box::default()
}

impl Artwork {
    pub fn slot(&mut self, file: &[u8]) -> std::io::Result<usize> {
        let path = crate::library::native_path(file)?;
        if let Some(&slot) = self.files.get(path) {
            return Ok(slot);
        }
        let slot = self.files.len();
        self.files.insert(path.into(), slot);
        Ok(slot)
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }
}

#[cfg(test)]
mod selection_tests {
    use crate::{
        browser::{
            screen,
            types::{Carousel, Preview},
        },
        charts::types::Format,
        library::empty_chart,
    };

    #[test]
    fn header_files_survive_note_loading_until_the_next_browser_update() {
        let mut picker = screen();
        let mut chart = empty_chart(0);
        assert!(!picker.select_preview(Preview::Keep, &chart.music));
        chart.music.set_track("MAIN", b"one.ogg");
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        assert!(!picker.select_preview(Preview::Advance, &chart.music));
        assert!(picker.select_preview(Preview::Restart, &chart.music));
        chart.music.set_track("GUITAR", b"second.ogg");
        assert_eq!(picker.playing().stems.len(), 1);
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        assert_eq!(picker.playing().stems.len(), 2);
        picker.stop_preview();
        assert!(picker.playing().stems.is_empty());
    }

    #[test]
    fn only_the_current_preview_can_append_beats_after_a_restart() {
        let mut picker = screen();
        let mut chart = empty_chart(0);
        chart.music.set_track("background", b"track.ogg");
        chart.timeline.preview = 10.;
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        picker.begin_preview(&mut chart, 60.);
        assert!(!picker.has_pending_beats());
        let first = picker.cue.beats.clone().unwrap();
        first.publish(&[1., 2.], 0.);
        assert!(picker.has_pending_beats());
        assert!(!picker.select_preview(Preview::Keep, &chart.music));
        picker.collect_beats(&mut chart);
        assert!(!picker.has_pending_beats());
        assert_eq!(chart.timeline.beats, [11., 12.]);
        assert!(picker.select_preview(Preview::Restart, &chart.music));
        picker.begin_preview(&mut chart, 60.);
        first.publish(&[3.], 0.);
        assert!(!picker.has_pending_beats());
        picker.cue.beats.as_ref().unwrap().publish(&[4.], 1.);
        picker.collect_beats(&mut chart);
        picker.collect_beats(&mut chart);
        assert_eq!(chart.timeline.beats, [11., 12., 14.]);
        picker.stop_preview();
        assert!(picker.cue.beats.is_none());
        assert_eq!(picker.cue.seconds, 0.);
    }

    #[test]
    fn jukebox_restarts_the_current_preview_once_from_the_beginning() {
        let mut picker = screen();
        let mut chart = empty_chart(0);
        chart.music.set_track("MAIN", b"song.ogg");
        chart.timeline.preview = 30.;
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        picker.begin_preview(&mut chart, 180.);
        assert_eq!(picker.cue.seconds, 30.);
        picker.shortcut(61, false);
        assert!(picker.select_preview(Preview::Keep, &chart.music));
        picker.begin_preview(&mut chart, 180.);
        assert_eq!(picker.cue.seconds, 0.);
        assert!(!picker.select_preview(Preview::Keep, &chart.music));
    }

    #[test]
    fn jukebox_never_probes_or_replaces_the_unset_start() {
        let mut picker = screen();
        let mut chart = empty_chart(0);
        chart.format = Format::Txt;
        chart.timeline.preview = f64::NAN;
        picker.jukebox = true;
        assert!(!picker.requires_duration(&chart));
        picker.begin_preview(&mut chart, 65.);
        assert_eq!(picker.cue.seconds, 0.);
        assert!(chart.timeline.preview.is_nan());
        picker.jukebox = false;
        assert!(picker.requires_duration(&chart));
        picker.begin_preview(&mut chart, 65.);
        assert_eq!(picker.cue.seconds, 30.);
        assert!(picker.cue.beats.is_some());
        assert!(!picker.requires_duration(&chart));
        chart.timeline.preview = f64::NAN;
        chart.format = Format::Ini;
        assert!(!picker.requires_duration(&chart));
        picker.begin_preview(&mut chart, 65.);
        assert_eq!(picker.cue.seconds, 5.);
        chart.timeline.preview = 0.;
        picker.begin_preview(&mut chart, 65.);
        assert!(picker.cue.beats.is_none());
    }

    #[test]
    fn unrelated_cover_entries_do_not_follow_the_playing_beat() {
        let mut picker = screen();
        let mut chart = empty_chart(0);
        chart.music.set_track("MAIN", b"one.ogg");
        chart.timeline.beats.push(0.);
        let mut layout = Carousel::default();
        assert!(!picker.follow_beats(&chart, &mut layout));
        picker.select_preview(Preview::Keep, &chart.music);
        assert!(picker.follow_beats(&chart, &mut layout));
        chart.timeline.beats.clear();
        chart
            .timeline
            .tempos
            .push(crate::charts::initial_tempo(120., 0.).unwrap());
        assert!(!picker.follow_beats(&chart, &mut layout));
        assert_eq!(layout.quarter, 0.125);
        chart.band.add_header("GUITAR");
        chart.timeline.preview = 10.;
        assert!(picker.follow_beats(&chart, &mut layout));
        assert!(layout.controllers);
        assert_eq!(layout.quarter, 0.);
        picker.begin_preview(&mut chart, 60.);
        assert!(picker.cue.beats.is_none());
        chart.band.parts.clear();
        chart.dance.tracks.push(Default::default());
        picker.begin_preview(&mut chart, 60.);
        assert!(picker.cue.beats.is_none());
        picker.stop_preview();
        assert!(!picker.follow_beats(&chart, &mut layout));
        assert!(!layout.controllers);
    }
}
