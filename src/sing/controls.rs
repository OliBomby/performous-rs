//! One navigation press can both claim an instrument and operate the
//! singing screen. Resolve the command first, then drain the joining keys
//! before handing the queue to the new instrument.
use super::{Stage, types::*};
use crate::input::types::{Action, Claim};
use crate::settings::types::Change;

/// Keep the in-song display modes independent of the menu's clamping.
/// A shortcut wraps even when a loaded value is outside its normal range.
fn shortcut_edit(key: Shortcut) -> Option<(&'static str, Change)> {
    Some(match key {
        Shortcut::Suppress => ("audio/suppress_center_channel", Change::Toggle),
        Shortcut::Vocals => ("audio/mute_vocals_track", Change::Toggle),
        Shortcut::Karaoke => ("game/karaoke_mode", Change::Cycle(2)),
        Shortcut::Text => ("game/Textstyle", Change::Cycle(1)),
        Shortcut::LyricShadow => ("game/lyric_shadow", Change::Toggle),
        Shortcut::Pitch => ("game/pitch", Change::Toggle),
        Shortcut::Webcam => ("graphic/webcam", Change::Toggle),
        Shortcut::VideoEarlier => ("audio/video_delay", Change::Decrease),
        Shortcut::VideoLater => ("audio/video_delay", Change::Increase),
        Shortcut::RoundTripDown => ("audio/round-trip", Change::Decrease),
        Shortcut::RoundTripUp => ("audio/round-trip", Change::Increase),
        Shortcut::ControllerEarlier => ("audio/controller_delay", Change::Decrease),
        Shortcut::ControllerLater => ("audio/controller_delay", Change::Increase),
        _ => return None,
    })
}

/// Keep each borrow local. Reentering after a reload may replace the
/// current chart, draw a progress screen, or dispatch another input.
pub(crate) fn stage_input(
    stage: &mut Stage,
    host: &mut impl super::Host,
    event: &ScreenInput<'_>,
) -> super::StageResult {
    if !stage.ready() {
        return Ok(());
    }
    let dance = !host.chart()?.dance.tracks.is_empty();
    let shortcut = stage.key(event, dance);
    if shortcut == Shortcut::Ignore {
        return Ok(());
    }
    if let Some((name, change)) = shortcut_edit(shortcut) {
        if shortcut == Shortcut::Webcam && !super::load::open_camera(stage, host) {
            return Ok(());
        }
        if shortcut == Shortcut::Suppress {
            host.output().toggle_center();
        }
        host.settings().setting(name).edit().apply(change)?;
        if shortcut == Shortcut::Vocals {
            let gain = if host.option(name)? { 0. } else { 1. };
            host.output().track_level("Vocals".into(), gain);
        }
        host.flash(name)?;
        if shortcut == Shortcut::Webcam {
            let paused = !host.option(name)?;
            stage.media.pause_camera(paused);
        }
    } else if matches!(shortcut, Shortcut::AdjustGap(_) | Shortcut::ResetGap) {
        stage.gap.set_ms(match shortcut {
            Shortcut::AdjustGap(delta) => stage.gap.ms() + delta,
            _ => 0,
        });
        let gap = stage.gap.ms();
        host.save_song_gap(gap)?;
        let label = host.label("Song timing")?;
        host.notice(&format!("{label} {gap:+} ms"));
    } else if shortcut == Shortcut::GenerateOffVocal {
        if !event.repeat {
            let message = host.output().generate_off_vocal(&host.chart()?.music);
            host.notice(&message);
        }
    } else if shortcut == Shortcut::CycleAudio {
        if !event.repeat
            && let Some(file) = host.output().cycle_audio()
        {
            host.notice(&file);
        }
    } else if shortcut == Shortcut::Reload {
        let start = super::Start::Reload(host.output().position());
        super::load_stage(stage, host, start)?;
        if stage.ready() {
            host.output().pause(false);
        }
    } else if shortcut == Shortcut::Restart {
        super::load_stage(stage, host, super::Start::Restart)?;
    } else if host.output().playback_shortcut(
        &*host.chart()?,
        shortcut,
        crate::playback::MIX_RATE.into(),
    ) {
        host.update(stage, &super::StageUpdate::ResetLyrics)?;
    }
    Ok(())
}

impl From<&Chart> for Tracks {
    fn from(chart: &Chart) -> Self {
        Self {
            dance: !chart.dance.tracks.is_empty(),
            guitars: chart.band.has_guitars(),
            drums: chart.band.has("Drums"),
        }
    }
}

impl Stage {
    // The device registration attempt can change the instrument count.
    // Read it after processing the batch, using the original audio position.
    pub(crate) fn after_join(
        &self,
        control: &Control,
        state: Playback,
        instruments: bool,
        singers: bool,
    ) -> Command {
        if control.command != Command::Start {
            return control.command;
        }
        if instruments || !singers {
            return Command::Ignore;
        }
        match self.phase(state.time, state.menu) {
            Phase::Finished => Command::Grade,
            Phase::Break => Command::Skip,
            _ => Command::Ignore,
        }
    }

    pub(crate) fn band_action(
        &self,
        time: f64,
        instruments: bool,
        menu: bool,
        paused: bool,
    ) -> BandAction {
        if !instruments {
            return if time < -0.5 {
                BandAction::Help
            } else {
                BandAction::None
            };
        }
        if (self.menu_open() || menu) != paused {
            BandAction::TogglePause
        } else {
            BandAction::None
        }
    }

    fn key(&mut self, event: &ScreenInput<'_>, dance: bool) -> Shortcut {
        // Even a mouse event cancels automatic duet selection.
        self.interact();
        if !event.pressed
            || !event.modified
            || self.has_results()
            || self.menu_open()
            || self.instruments.playing()
        {
            return Shortcut::Ignore;
        }
        super::shortcut(event.code, event.shift, dance)
    }

    pub fn control(
        &mut self,
        tracks: Tracks,
        playback: Playback,
        event: &Action,
        timeout: u32,
    ) -> Control {
        self.interact();
        self.arm_results(timeout);
        let participant = tracks.participates(event.device);
        let command = self.navigation(playback, event.button, participant);
        let try_join = participant
            && event.repeat == 0
            && !playback.results
            && !matches!(command, Command::Last | Command::Songs | Command::Playlist);
        if command == Command::Open {
            self.set_menu(true);
        }
        Control { command, try_join }
    }
}

pub(crate) fn join_attempt(claim: &mut Claim) -> Join {
    let mut result = Join::Ignore;
    while let Some(event) = claim.events.next_event() {
        if event.value != 0. {
            result = super::join(claim.device, event.button, result);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        guitar::cached_band,
        input::{
            self,
            types::{DevType, InputEvent, NavButton, NavMenu, Source, SourceType},
        },
        library::empty_chart,
    };

    fn guitar() -> Action {
        Action {
            source: Source {
                kind: SourceType::Joystick,
                device: 42,
                channel: 0,
            },
            device: DevType::Guitar,
            button: NavButton::Start,
            menu: NavMenu::None,
            time: 37,
            repeat: 0,
        }
    }

    #[test]
    fn track_snapshot_preserves_a_dance_join_if_the_chart_is_replaced() {
        let mut chart = empty_chart(0);
        chart.dance = crate::charts::cached_dance();
        let tracks = Tracks::from(&chart);
        chart.dance.tracks.clear();
        assert!(tracks.participates(DevType::DancePad));
        assert!(!tracks.participates(DevType::Guitar));
        assert!(!Tracks::from(&chart).participates(DevType::DancePad));
    }

    #[test]
    fn only_a_first_press_during_play_can_claim_a_matching_part() {
        let mut stage = Stage::default();
        let mut chart = empty_chart(0);
        let mut event = guitar();
        let mut state = Playback {
            time: 12.,
            playing: true,
            ..Default::default()
        };
        assert!(
            !stage
                .control(Tracks::from(&chart), state, &event, 5)
                .try_join
        );
        chart.band = cached_band(false, false, true);
        let start = stage.control(Tracks::from(&chart), state, &event, 5);
        assert!(start.try_join);
        assert_eq!(start.command, Command::Start);
        event.repeat = 1;
        assert!(
            !stage
                .control(Tracks::from(&chart), state, &event, 5)
                .try_join
        );
        event.repeat = 0;
        state.results = true;
        let finish = stage.control(Tracks::from(&chart), state, &event, 5);
        assert_eq!(finish.command, Command::Fade);
        assert!(!finish.try_join);
        event.button = NavButton::Cancel;
        state.time = -0.75;
        state.results = false;
        let cancel = stage.control(Tracks::from(&chart), state, &event, 5);
        assert_eq!(cancel.command, Command::Playlist);
        assert!(!cancel.try_join);
        state.menu = true;
        assert!(
            !stage
                .control(Tracks::from(&chart), state, &event, 5)
                .try_join
        );
        event.button = NavButton::Start;
        assert!(
            stage
                .control(Tracks::from(&chart), state, &event, 5)
                .try_join
        );
    }

    #[test]
    fn the_join_batch_is_consumed_even_after_a_wrong_button() {
        let action = guitar();
        let mut claim = Claim {
            source: action.source,
            device: action.device,
            events: input::queue(),
        };
        let press = |button, value| InputEvent {
            source: action.source,
            device: action.device,
            button,
            value,
            hw: 0,
            nav: NavButton::None,
            time: 0,
        };
        claim.events.push(press(input::GUITAR_RED, 0.));
        claim.events.push(press(input::GUITAR_GREEN, 1.));
        claim.events.push(press(input::GUITAR_WHAMMY, -0.25));
        assert_eq!(join_attempt(&mut claim), Join::Accept);
        assert_eq!(join_attempt(&mut claim), Join::Ignore);
        claim.events.push(press(input::GUITAR_RED, 1.));
        claim.events.push(press(input::GUITAR_GREEN, 1.));
        assert_eq!(join_attempt(&mut claim), Join::Hint);
        assert_eq!(join_attempt(&mut claim), Join::Ignore);
    }

    #[test]
    fn performance_shortcuts_edit_the_same_live_controls_as_the_menus() {
        use crate::settings::{blank_item, types::Bounds};
        let limits = Bounds {
            minimum: -0.5,
            maximum: 0.5,
            step: 0.01,
        };
        let mut option = blank_item("bool");
        for (code, name) in [
            (6, "audio/suppress_center_channel"),
            (25, "audio/mute_vocals_track"),
            (26, "game/pitch"),
            (15, "game/lyric_shadow"),
            (4, "graphic/webcam"),
        ] {
            let (key, change) = shortcut_edit(crate::sing::shortcut(code, false, false)).unwrap();
            assert_eq!(key, name);
            option.apply(change).unwrap();
            assert!(option.flag().unwrap());
            option.apply(change).unwrap();
            assert!(!option.flag().unwrap());
        }
        let mut option = blank_item("uint");
        for (code, name, sequence) in [
            (14, "game/karaoke_mode", [1, 2, 0, 1]),
            (11, "game/Textstyle", [1, 0, 1, 0]),
        ] {
            let (key, change) = shortcut_edit(crate::sing::shortcut(code, false, false)).unwrap();
            assert_eq!(key, name);
            option.set_count(0).unwrap();
            for expected in sequence {
                option.apply(change).unwrap();
                assert_eq!(option.count().unwrap(), expected);
            }
            option.set_count(u16::MAX).unwrap();
            option.apply(change).unwrap();
            assert_eq!(option.count().unwrap(), 0);
        }
        let mut option = blank_item("float");
        option.bounds = limits;
        for (code, name) in [
            (54, "audio/video_delay"),
            (45, "audio/round-trip"),
            (47, "audio/controller_delay"),
        ] {
            let (first, earlier) =
                shortcut_edit(crate::sing::shortcut(code, false, false)).unwrap();
            let (second, later) =
                shortcut_edit(crate::sing::shortcut(code + 1, true, true)).unwrap();
            assert_eq!((first, second), (name, name));
            option.set_decimal(0.0).unwrap();
            option.apply(earlier).unwrap();
            assert_eq!(option.decimal().unwrap(), -0.01);
            option.apply(later).unwrap();
            assert_eq!(option.decimal().unwrap(), 0.0);
            option.set_decimal(0.5).unwrap();
            option.apply(later).unwrap();
            assert_eq!(option.decimal().unwrap(), 0.5);
        }
        for code in [0, 21, 22, 74, 79, 80] {
            assert!(shortcut_edit(crate::sing::shortcut(code, false, false)).is_none());
        }
    }
}

#[cfg(test)]
mod stage_tests {
    use super::*;
    use crate::animation::WALL;

    #[test]
    fn start_resolves_after_a_join_before_seeking_or_grading() {
        let mut stage = Stage::default();
        stage.set_notes(vec![Span { begin: 7., end: 9. }]);
        let mut press = Control {
            command: Command::Start,
            try_join: true,
        };
        let mut playback = Playback::default();
        assert_eq!(
            stage.after_join(&press, playback, false, true),
            Command::Skip
        );
        assert_eq!(
            stage.after_join(&press, playback, true, true),
            Command::Ignore
        );
        assert_eq!(
            stage.after_join(&press, playback, false, false),
            Command::Ignore
        );
        playback.time = 3.;
        assert_eq!(
            stage.after_join(&press, playback, false, true),
            Command::Ignore
        );
        playback.time = 9.001;
        assert_eq!(
            stage.after_join(&press, playback, false, true),
            Command::Grade
        );
        playback.menu = true;
        assert_eq!(
            stage.after_join(&press, playback, false, true),
            Command::Ignore
        );
        press.command = Command::Select;
        assert_eq!(
            stage.after_join(&press, playback, true, true),
            Command::Select
        );
    }

    #[test]
    fn released_reload_keys_only_cancel_the_default_start() {
        let desktop = crate::game::desktop();
        let mut stage = Stage::default();
        stage.set_menu(false);
        let mut key = |kind, modifiers| {
            let event = desktop.screen_input(kind, 21, modifiers, 0xc0, &[]);
            stage.key(&event, false)
        };
        assert_eq!(key(0x301, 0x41), Shortcut::Ignore);
        assert_eq!(key(0x300, 0x41), Shortcut::Reload);
        assert_eq!(key(0x300, 0x40), Shortcut::Restart);
    }

    #[test]
    fn raw_events_cancel_default_start_even_when_shortcuts_are_blocked() {
        WALL.set(0);
        let mut stage = Stage::default();
        stage.start();
        for second in 1..=10 {
            WALL.set(second * 1_000_000_000);
            assert_eq!(stage.start_default(), second == 10);
        }
        assert!(stage.start_default());
        let desktop = crate::game::desktop();
        let key = |code| desktop.screen_input(0x300, code, 0x40, 0xc0, &[]);
        let motion = desktop.screen_input(0x400, 0, 0, 0, &[]);
        assert_eq!(stage.key(&motion, false), Shortcut::Ignore);
        assert!(!stage.start_default());
        stage.set_menu(true);
        assert_eq!(stage.key(&key(25), false), Shortcut::Ignore);
        stage.set_menu(false);
        assert_eq!(stage.key(&key(25), false), Shortcut::Vocals);
        assert_eq!(stage.key(&key(80), true), Shortcut::Ignore);
        assert_eq!(stage.key(&key(80), false), Shortcut::Backward);
        let plain = desktop.screen_input(0x300, 21, 0, 0xc0, &[]);
        assert_eq!(stage.key(&plain, false), Shortcut::Ignore);
    }

    #[test]
    fn only_a_live_instrument_can_pause_the_band() {
        let mut stage = Stage::default();
        stage.set_menu(false);
        assert_eq!(
            stage.band_action(-0.75, false, false, true),
            BandAction::Help
        );
        assert_eq!(
            stage.band_action(-0.5, false, false, true),
            BandAction::None
        );
        assert_eq!(
            stage.band_action(-0.75, true, false, true),
            BandAction::TogglePause
        );
        assert_eq!(
            stage.band_action(-0.75, true, true, false),
            BandAction::TogglePause
        );
        stage.set_menu(true);
        assert_eq!(
            stage.band_action(0., true, false, false),
            BandAction::TogglePause
        );
        assert_eq!(stage.band_action(0., true, false, true), BandAction::None);
        assert_eq!(stage.band_action(0., false, false, false), BandAction::None);
    }
}
