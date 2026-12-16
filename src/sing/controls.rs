//! One navigation press can both claim an instrument and operate the
//! singing screen. Resolve the command first, then drain the joining keys
//! before handing the queue to the new instrument.
use super::{Stage, ffi::*};
use crate::input::ffi::{Action, Claim};
use crate::settings::ffi::Edit;

/// Keep the in-song display modes independent of the menu's clamping.
/// A shortcut wraps even when a loaded value is outside its normal range.
pub fn shortcut_edit(key: Shortcut) -> Edit {
    use crate::settings::ffi::Change;

    let (name, change) = match key {
        Shortcut::Suppress => ("audio/suppress_center_channel", Change::Toggle),
        Shortcut::Vocals => ("audio/mute_vocals_track", Change::Toggle),
        Shortcut::Karaoke => ("game/karaoke_mode", Change::Cycle(2)),
        Shortcut::Text => ("game/Textstyle", Change::Cycle(1)),
        Shortcut::Pitch => ("game/pitch", Change::Toggle),
        Shortcut::Webcam => ("graphic/webcam", Change::Toggle),
        Shortcut::VideoEarlier => ("audio/video_delay", Change::Decrease),
        Shortcut::VideoLater => ("audio/video_delay", Change::Increase),
        Shortcut::RoundTripDown => ("audio/round-trip", Change::Decrease),
        Shortcut::RoundTripUp => ("audio/round-trip", Change::Increase),
        Shortcut::ControllerEarlier => ("audio/controller_delay", Change::Decrease),
        Shortcut::ControllerLater => ("audio/controller_delay", Change::Increase),
        _ => ("", Change::Unchanged),
    };
    Edit { name, change }
}

#[derive(Debug, Default, Copy, Clone)]
struct StageKey {
    code: u32,
    modified: bool,
    shift: bool,
    results: bool,
    playing_instrument: bool,
    dance: bool,
}
struct Hotkey {
    shortcut: Shortcut,
    edit: Edit,
}

impl StageKey {
    fn from_event(
        event: &crate::game::ffi::ScreenInput<'_>,
        dance: bool,
        results: bool,
        playing_instrument: bool,
    ) -> Self {
        if !event.pressed {
            return Self::default();
        }
        Self {
            code: event.code,
            modified: event.modified,
            shift: event.shift,
            dance,
            results,
            playing_instrument,
        }
    }
}

/// Keep each borrow local. Reentering after a reload may replace the
/// current chart, draw a progress screen, or dispatch another input.
pub(crate) fn stage_input(
    stage: &mut Stage,
    mut host: std::pin::Pin<&mut impl super::Host>,
    event: &ScreenInput<'_>,
) -> super::StageResult {
    if !stage.ready() {
        return Ok(());
    }
    let input = StageKey::from_event(
        event,
        !host.chart()?.dance.tracks.is_empty(),
        stage.has_results(),
        event.pressed && stage.instruments.playing(),
    );
    let Hotkey { shortcut, edit } = stage.key(input);
    if shortcut == Shortcut::Ignore {
        return Ok(());
    }
    if !edit.name.is_empty() {
        if shortcut == Shortcut::Webcam && !super::load::open_camera(stage, host.as_mut()) {
            return Ok(());
        }
        if shortcut == Shortcut::Suppress {
            host.output().toggle_center();
        }
        host.settings().setting(edit.name).edit().apply(&edit)?;
        if shortcut == Shortcut::Vocals {
            let gain = if host.option(edit.name)? { 0. } else { 1. };
            host.output().track_level("Vocals".into(), gain);
        }
        host.as_mut().flash(edit.name)?;
        if shortcut == Shortcut::Webcam {
            let paused = !host.option(edit.name)?;
            stage.media.pause_camera(paused);
        }
    } else if matches!(shortcut, Shortcut::Reload | Shortcut::Restart) {
        let position = host.output().position();
        super::leave_stage(stage, host.as_mut())?;
        host.as_mut().load(crate::library::ffi::LoadPass::Reload)?;
        // A failed reload can retain the old flag. Mirror the committed
        // chart in the catalog before re-entering the stage.
        let broken = host.chart()?.is_broken();
        host.as_mut().mark_broken(broken);
        super::load_stage(stage, host.as_mut())?;
        if stage.ready() && shortcut == Shortcut::Reload {
            host.output().pause(true);
            std::thread::sleep(std::time::Duration::from_millis(500));
            host.output().seek_all(position, false);
        }
    } else if host.output().playback_shortcut(
        host.chart()?,
        shortcut,
        crate::playback::MIX_RATE.into(),
    ) {
        host.as_mut()
            .update(stage, &super::StageUpdate::ResetLyrics)?;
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
    pub fn after_join(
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

    pub fn band_action(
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

    fn key(&mut self, input: StageKey) -> Hotkey {
        // Even a mouse event cancels automatic duet selection.
        self.interact();
        let shortcut =
            if input.modified && !input.results && !self.menu_open() && !input.playing_instrument {
                super::shortcut(input.code, input.shift, input.dance)
            } else {
                Shortcut::Ignore
            };
        Hotkey {
            shortcut,
            edit: shortcut_edit(shortcut),
        }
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

pub fn join_attempt(claim: &mut Claim) -> Join {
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
            ffi::{InputEvent, NavMenu, Source, SourceType},
        },
        library::empty_chart,
    };

    fn guitar() -> Action {
        Action {
            source: Source {
                kind: SourceType::JOYSTICK,
                device: 42,
                channel: 0,
            },
            device: DevType::GUITAR,
            button: NavButton::START,
            menu: NavMenu::NONE,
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
        assert!(tracks.participates(DevType::DANCEPAD));
        assert!(!tracks.participates(DevType::GUITAR));
        assert!(!Tracks::from(&chart).participates(DevType::DANCEPAD));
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
        event.button = NavButton::CANCEL;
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
        event.button = NavButton::START;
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
            nav: NavButton::NONE,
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
        use crate::settings::ffi::{Bounds, Control as Setting};
        let limits = Bounds {
            minimum: -0.5,
            maximum: 0.5,
            step: 0.01,
        };
        let mut option = Setting::default();
        for (code, name) in [
            (6, "audio/suppress_center_channel"),
            (25, "audio/mute_vocals_track"),
            (26, "game/pitch"),
            (4, "graphic/webcam"),
        ] {
            let edit = shortcut_edit(crate::sing::shortcut(code, false, false));
            assert_eq!(edit.name, name);
            option.adjust(&edit, limits);
            assert!(option.current.flag);
            option.adjust(&edit, limits);
            assert!(!option.current.flag);
        }
        for (code, name, sequence) in [
            (14, "game/karaoke_mode", [1, 2, 0, 1]),
            (11, "game/Textstyle", [1, 0, 1, 0]),
        ] {
            let edit = shortcut_edit(crate::sing::shortcut(code, false, false));
            assert_eq!(edit.name, name);
            option.current.count = 0;
            for expected in sequence {
                option.adjust(&edit, limits);
                assert_eq!(option.current.count, expected);
            }
            option.current.count = u16::MAX;
            option.adjust(&edit, limits);
            assert_eq!(option.current.count, 0);
        }
        for (code, name) in [
            (54, "audio/video_delay"),
            (45, "audio/round-trip"),
            (47, "audio/controller_delay"),
        ] {
            let earlier = shortcut_edit(crate::sing::shortcut(code, false, false));
            let later = shortcut_edit(crate::sing::shortcut(code + 1, true, true));
            assert_eq!(earlier.name, name);
            assert_eq!(later.name, name);
            option.current.decimal = 0.0;
            option.adjust(&earlier, limits);
            assert_eq!(option.current.decimal, -0.01);
            option.adjust(&later, limits);
            assert_eq!(option.current.decimal, 0.0);
            option.current.decimal = 0.5;
            option.adjust(&later, limits);
            assert_eq!(option.current.decimal, 0.5);
        }
        for code in [0, 21, 22, 74, 79, 80] {
            let edit = shortcut_edit(crate::sing::shortcut(code, false, false));
            assert!(edit.name.is_empty());
            let before = option.current;
            option.adjust(&edit, limits);
            assert_eq!(option.current, before);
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
        let mut event = crate::game::ffi::ScreenInput {
            action: crate::game::ffi::Key::Forward,
            pressed: false,
            typed: false,
            code: 21,
            modified: true,
            alt: false,
            shift: true,
            backspace: false,
            text: &[],
        };
        let mut stage = Stage::default();
        stage.set_menu(false);
        let mut next = |event: &crate::game::ffi::ScreenInput<'_>| {
            stage
                .key(StageKey::from_event(event, false, false, false))
                .shortcut
        };
        assert_eq!(next(&event), Shortcut::Ignore);
        event.pressed = true;
        assert_eq!(next(&event), Shortcut::Reload);
        event.shift = false;
        assert_eq!(next(&event), Shortcut::Restart);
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
        let mut key = StageKey::default();
        assert_eq!(stage.key(key).shortcut, Shortcut::Ignore);
        assert!(!stage.start_default());
        key.code = 25;
        key.modified = true;
        stage.set_menu(true);
        assert_eq!(stage.key(key).shortcut, Shortcut::Ignore);
        stage.set_menu(false);
        key.results = true;
        assert_eq!(stage.key(key).shortcut, Shortcut::Ignore);
        key.results = false;
        key.playing_instrument = true;
        assert_eq!(stage.key(key).shortcut, Shortcut::Ignore);
        key.playing_instrument = false;
        let command = stage.key(key);
        assert_eq!(command.shortcut, Shortcut::Vocals);
        assert_eq!(command.edit.name, "audio/mute_vocals_track");
        key.code = 80;
        key.dance = true;
        assert_eq!(stage.key(key).shortcut, Shortcut::Ignore);
        key.code = 21;
        key.shift = true;
        assert_eq!(stage.key(key).shortcut, Shortcut::Reload);
        key.modified = false;
        assert_eq!(stage.key(key).shortcut, Shortcut::Ignore);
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
