//! Global screen transitions, shortcuts, loading progress and notifications.
use crate::{
    animation::Animation,
    input::{
        Router,
        types::{Action, NavButton},
    },
};
use sdl2::keyboard::Scancode;
use std::cell::{Cell, RefCell};

mod session;

pub(crate) use session::open_game;
mod views;
use views::View;
mod events;
pub(crate) use events::EventSource;
pub(crate) use events::Source;

mod frames;
pub(crate) use frames::Running;

pub mod types {
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Key {
        Forward,
        Fullscreen,
        Handled,
    }
    #[derive(Debug, Default)]
    pub struct PlatformInput {
        pub present: bool,
        pub repeat: bool,
        pub kind: u32,
        /// Layout-aware shortcut code and the physical key for instruments.
        pub code: u32,
        pub physical: Option<u32>,
        pub modifiers: u16,
        pub shortcut: u16,
        pub text: [u8; 32],
        pub time: i64,
    }
    /// The text borrows the current input buffer only during screen dispatch.
    #[derive(Debug)]
    pub struct ScreenInput<'a> {
        pub action: Key,
        pub pressed: bool,
        pub repeat: bool,
        pub typed: bool,
        pub code: u32,
        pub modified: bool,
        pub alt: bool,
        pub shift: bool,
        pub backspace: bool,
        pub text: &'a [u8],
    }
    #[repr(u8)]
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Layer {
        Screen,
        Loading,
        Notifications,
    }

    #[derive(Debug, Default)]
    pub struct Loading {
        pub count: usize,
        pub centers: [f32; 21],
        pub radius: f32,
        pub alpha: f32,
    }
    #[derive(Debug, Default)]
    pub struct Flash {
        pub visible: bool,
        pub alpha: f32,
    }
    #[derive(Debug)]
    pub struct DialogLayout {
        pub height: f32,
        pub right: f32,
        pub top: f32,
        pub text_right: f32,
        pub text_top: f32,
    }
}
use types::*;

mod banners;
pub(crate) use banners::banners;
pub use banners::{BannerArt, Banners, Notification, notification};

/// Screen names are part of the settings schema. Only the intro menu
/// reads them from text. All internal navigation uses these destinations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScreenId {
    Intro,
    Songs,
    Sing,
    Practice,
    AudioDevices,
    Paths,
    Players,
    Playlist,
}

impl ScreenId {
    const ALL: [Self; 8] = [
        Self::Intro,
        Self::Songs,
        Self::Sing,
        Self::Practice,
        Self::AudioDevices,
        Self::Paths,
        Self::Players,
        Self::Playlist,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Songs => "Songs",
            Self::Sing => "Sing",
            Self::Practice => "Practice",
            Self::AudioDevices => "AudioDevices",
            Self::Paths => "Paths",
            Self::Players => "Players",
            Self::Playlist => "Playlist",
        }
    }

    pub(crate) fn named(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|id| id.name() == name)
            .ok_or_else(|| format!("Screen {name} does not exist"))
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Transition {
    Leave(ScreenId),
    Enter(ScreenId),
}

#[derive(Default)]
pub struct Desktop {
    pub(crate) camera_enabled: bool,
    screens: [Option<RefCell<View>>; ScreenId::ALL.len()],
    pending: Cell<Option<ScreenId>>,
    active: Cell<Option<ScreenId>>,
    finished: Cell<bool>,
    screenshot: Cell<bool>,
}

pub fn desktop() -> Box<Desktop> {
    Box::default()
}

impl Desktop {
    pub(crate) fn has_stage(&self) -> bool {
        self.screens[ScreenId::Sing as usize].is_some()
    }

    pub(crate) fn is_intro(&self) -> bool {
        self.active.get() == Some(ScreenId::Intro)
    }

    pub(crate) fn practice(
        &self,
        router: &mut Router,
        output: &crate::playback::Output,
        event: &Action,
    ) {
        use crate::menu::{practice_action, types::Action as MenuAction};
        match practice_action(event.button) {
            MenuAction::ReturnHome => self.activate(ScreenId::Intro),
            MenuAction::Pause => output.pause(!output.paused()),
            _ => {}
        }
        // A navigation press can also carry drum hits. Consume the entire
        // batch even when the press just requested a screen change.
        if let Ok(mut device) = router.claim(event.source) {
            loop {
                let sample = next_practice_sample(&mut device);
                if sample.is_empty() {
                    break;
                }
                output.trigger(sample.to_owned());
            }
        }
    }

    /// Queue a screen change so the current handler can finish using its view.
    /// The last request before the next transition wins.
    pub fn activate(&self, screen: ScreenId) {
        self.pending.set(Some(screen));
    }

    // Consume a request before exit/enter callbacks. Either callback may
    // schedule the next transition without replacing the one in progress.
    fn transition(
        &self,
        mut visit: impl FnMut(&Self, Transition) -> crate::graph::AssetResult<()>,
    ) -> crate::graph::AssetResult<()> {
        if let Some(next) = self.pending.take() {
            if let Some(current) = self.active.get() {
                visit(self, Transition::Leave(current))?;
            }
            self.active.set(None);
            visit(self, Transition::Enter(next))?;
            self.active.set(Some(next));
        }
        Ok(())
    }

    #[cfg(test)]
    fn update_screen(&self) -> crate::graph::AssetResult<()> {
        self.transition(|_, _| Ok(()))
    }

    pub fn finish(&self) {
        self.finished.set(true);
    }
    pub fn finished(&self) -> bool {
        self.finished.get()
    }

    /// Screens receive releases, pointer motion and quit events so any
    /// activity can cancel auto-join.
    pub fn screen_input<'a>(
        &self,
        kind: u32,
        code: u32,
        modifiers: u16,
        shortcut: u16,
        text: &'a [u8],
    ) -> ScreenInput<'a> {
        const QUIT: u32 = 0x100;
        const KEY_DOWN: u32 = 0x300;
        const TEXT_INPUT: u32 = 0x303;
        if kind == QUIT {
            self.finish();
        }
        let pressed = kind == KEY_DOWN;
        let typed = kind == TEXT_INPUT;
        ScreenInput {
            action: if pressed {
                self.key(code, modifiers, shortcut)
            } else {
                Key::Forward
            },
            pressed,
            repeat: false,
            typed,
            code: if pressed { code } else { 0 },
            modified: pressed && modifiers & shortcut != 0,
            alt: pressed && modifiers & 0x300 != 0,
            shift: pressed && modifiers & 3 != 0,
            backspace: pressed && code == Scancode::Backspace as u32,
            text: if typed { text } else { &[] },
        }
    }

    fn key(&self, code: u32, modifiers: u16, shortcut: u16) -> Key {
        const CTRL: u16 = 0xc0;
        const ALT: u16 = 0x300;
        const GUI: u16 = 0xc00;
        let Some(key) = Scancode::from_i32(code as i32) else {
            return Key::Forward;
        };
        match key {
            Scancode::Return | Scancode::KpEnter if modifiers & ALT != 0 => Key::Fullscreen,
            Scancode::F if modifiers & CTRL != 0 && modifiers & GUI != 0 => Key::Fullscreen,
            Scancode::F11 => Key::Fullscreen,
            Scancode::F12 if modifiers & shortcut == 0 => Key::Forward,
            Scancode::PrintScreen | Scancode::F12 => {
                self.screenshot.set(true);
                Key::Handled
            }
            Scancode::F4 if modifiers & ALT != 0 => {
                self.finish();
                Key::Handled
            }
            _ => Key::Forward,
        }
    }

    pub(crate) fn take_screenshot(&self) -> bool {
        self.screenshot.take()
    }

    fn volume(&self, button: NavButton) -> Option<(&'static str, i32)> {
        let direction = match button {
            NavButton::VolumeUp => 1,
            NavButton::VolumeDown => -1,
            _ => return None,
        };
        let key = if matches!(self.active.get(), Some(ScreenId::Sing | ScreenId::Practice)) {
            "audio/music_volume"
        } else {
            "audio/preview_volume"
        };
        Some((key, direction))
    }
}

const DRUMS: [&str; 5] = [
    "drum bass",
    "drum snare",
    "drum hi-hat",
    "drum tom1",
    "drum cymbal",
];

const GUITAR_MISSES: [&str; 6] = [
    "guitar fail1",
    "guitar fail2",
    "guitar fail3",
    "guitar fail4",
    "guitar fail5",
    "guitar fail6",
];

pub fn miss_sample(drums: bool, fret: u32) -> &'static str {
    let names: &[&str] = if drums { &DRUMS } else { &GUITAR_MISSES };
    names[fret as usize % names.len()]
}

fn next_practice_sample(claim: &mut crate::input::types::Claim) -> &'static str {
    while let Some(event) = claim.events.next_event() {
        let sample = practice_sample(claim.device, event.button, event.value);
        if !sample.is_empty() {
            return sample;
        }
    }
    ""
}

pub(crate) fn practice_sample(
    device: crate::input::types::DevType,
    button: u32,
    value: f64,
) -> &'static str {
    if device == crate::input::types::DevType::Drums && value != 0.0 {
        miss_sample(true, button & 0xff)
    } else {
        ""
    }
}

pub struct Sample {
    pub name: String,
    pub filename: String,
}

pub fn samples() -> Vec<Sample> {
    let mut list = Vec::with_capacity(12);
    for name in DRUMS.into_iter().chain(GUITAR_MISSES) {
        list.push(Sample {
            name: name.into(),
            filename: format!("sounds/{}.ogg", name.replace(' ', "_")),
        });
    }
    list.push(Sample {
        name: "notice.ogg".into(),
        filename: "notice.ogg".into(),
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;
    use ScreenId::{Intro, Sing, Songs};

    #[test]
    fn practice_claims_hits_while_pausing_and_leaving_the_screen() {
        use crate::input::{
            self,
            types::{DevType, NavMenu},
        };
        let game = desktop();
        let mut router = input::router();
        router.enable_devices(true);
        let output = crate::playback::output();
        output.pause(false);
        let mut hit = input::joystick_button(7, 0, true, 0);
        hit.device = DevType::Drums;
        hit.button = 0x201;
        let mut event = Action {
            source: hit.source,
            device: hit.device,
            button: NavButton::Pause,
            menu: NavMenu::None,
            time: 0,
            repeat: 0,
        };
        assert!(router.direct(&mut hit));
        game.practice(&mut router, &output, &event);
        assert!(output.paused());
        assert!(!router.can_claim(hit.source.key()));
        event.button = NavButton::Start;
        hit.value = 0.;
        assert!(router.direct(&mut hit));
        game.practice(&mut router, &output, &event);
        assert!(!router.can_claim(hit.source.key()));
        assert_eq!(game.pending.get(), Some(Intro));
    }

    #[test]
    fn practice_keeps_drum_hit_order_and_consumes_releases() {
        use crate::input::{self, types::DevType};
        let mut event = input::joystick_button(7, 0, true, 0);
        let mut claim = input::types::Claim {
            source: event.source,
            device: DevType::Drums,
            events: input::queue(),
        };
        for (button, value) in [(0, 1.), (0, 0.), (0x201, 0.25), (0x201, 0.)] {
            event.button = button;
            event.value = value;
            claim.events.push(event);
        }
        assert_eq!(next_practice_sample(&mut claim), "drum bass");
        assert_eq!(next_practice_sample(&mut claim), "drum snare");
        assert_eq!(next_practice_sample(&mut claim), "");
        assert!(claim.events.next_event().is_none());
        claim.device = DevType::Guitar;
        event.value = 1.;
        claim.events.push(event);
        assert_eq!(next_practice_sample(&mut claim), "");
        assert!(claim.events.next_event().is_none());
    }

    #[test]
    fn transitions_consume_one_request_even_when_both_views_queue_another() {
        let game = desktop();
        game.activate(ScreenId::Intro);
        let mut events = vec![];
        for _ in 0..4 {
            game.transition(|state, change| {
                events.push(change);
                match change {
                    Transition::Leave(index) => {
                        assert_eq!(state.active.get(), Some(index));
                        if index == Intro {
                            state.activate(ScreenId::Intro);
                        }
                    }
                    Transition::Enter(index) => {
                        assert!(state.active.get().is_none());
                        match index {
                            Intro => state.activate(Songs),
                            Songs => state.activate(Sing),
                            _ => {}
                        }
                    }
                }
                Ok(())
            })
            .unwrap();
        }
        use Transition::{Enter, Leave};
        assert_eq!(
            events,
            [
                Enter(Intro),
                Leave(Intro),
                Enter(Songs),
                Leave(Songs),
                Enter(Sing)
            ]
        );
        assert_eq!(game.active.get(), Some(Sing));
    }

    #[test]
    fn transition_failure_preserves_the_last_completed_boundary() {
        let game = desktop();
        game.activate(ScreenId::Songs);
        game.update_screen().unwrap();
        game.activate(ScreenId::Songs);
        let error = game.transition(|_, _| Err("leave".into())).unwrap_err();
        assert_eq!(error.to_string(), "leave");
        assert!(game.active.get().is_some());
        game.activate(ScreenId::Songs);
        let error = game
            .transition(|_, op| match op {
                Transition::Leave(_) => Ok(()),
                Transition::Enter(_) => Err("enter".into()),
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "enter");
        assert!(game.active.get().is_none());
    }

    #[test]
    fn screen_requests_keep_their_volume_target_until_the_transition() {
        let game = desktop();
        game.activate(Sing);
        assert_eq!(game.pending.get(), Some(Sing));
        assert!(game.active.get().is_none());
        game.update_screen().unwrap();
        assert_eq!(game.active.get(), Some(Sing));
        game.activate(Songs);
        assert_eq!(
            game.volume(NavButton::VolumeDown),
            Some(("audio/music_volume", -1))
        );
        game.update_screen().unwrap();
        assert_eq!(
            game.volume(NavButton::VolumeUp),
            Some(("audio/preview_volume", 1))
        );
        assert!(game.pending.get().is_none());
    }

    #[test]
    fn screen_can_request_a_transition_and_finish_while_its_slot_is_borrowed() {
        let mut game = desktop();
        game.screens[Sing as usize] = Some(RefCell::new(View::Stage(crate::sing::stage())));
        let _view = game.screens[Sing as usize].as_ref().unwrap().borrow_mut();
        game.activate(Songs);
        game.finish();
        assert!(game.finished());
        assert_eq!(game.pending.get(), Some(Songs));
    }

    #[test]
    fn shortcuts_coalesce_screenshots_and_preserve_unhandled_keys() {
        let game = desktop();
        for (code, mods) in [(40, 0x100), (88, 0x200), (9, 0x440), (68, 0)] {
            assert_eq!(game.key(code, mods, 0xc0), Key::Fullscreen);
        }
        assert_eq!(game.key(9, 0x40, 0xc0), Key::Forward);
        assert_eq!(game.key(69, 0, 0xc0), Key::Forward);
        assert!(!game.take_screenshot());
        assert_eq!(game.key(69, 0x40, 0xc0), Key::Handled);
        assert_eq!(game.key(70, 0, 0xc0), Key::Handled);
        assert!(game.take_screenshot());
        assert!(!game.take_screenshot());
        assert!(!game.finished());
        assert_eq!(game.key(61, 0x100, 0xc0), Key::Handled);
        assert!(game.finished());
    }

    #[test]
    fn dialog_enters_holds_leaves_and_restarts_at_the_top() {
        WALL.set(0);
        let panel = notification();
        let top = -0.10_f32 + 0.11;
        assert_eq!(panel.layout().top, top - 1.0);
        WALL.set(250_000_000);
        let layout = panel.layout();
        assert_eq!(layout.top, top - 0.75);
        assert_eq!(layout.text_top, 0.08_f32 - 0.10 + 0.11 - 0.75);
        for second in 1..=7 {
            WALL.set(second * 1_000_000_000);
            assert_eq!(panel.layout().top, top);
        }
        WALL.set(7_500_000_000);
        assert_eq!(panel.layout().top, top - 0.5);
        assert_eq!(notification().layout().top, top - 1.0);
        WALL.set(10_000_000_000);
        assert_eq!(panel.layout().top, top - 1.0);
    }

    #[test]
    fn flash_logo_and_dialog_use_the_same_animation_clock() {
        WALL.set(0);
        let mut game = banners::Overlay::new();
        game.flash(0.5, 0.5, 1.0);
        game.show_logo(true);
        game.dialog();
        assert!(!game.message().visible);
        WALL.set(250_000_000);
        assert_eq!(game.message().alpha, 0.5);
        WALL.set(1_000_000_000);
        assert_eq!(game.message().alpha, 1.0);
        assert_eq!(game.logo_y(), -0.1 + 0.11 * 0.5);
        assert!(!game.dialog_expired());
        WALL.set(1_500_000_000);
        assert_eq!(game.message().alpha, 0.5);
        WALL.set(2_000_000_000);
        assert_eq!(game.message().alpha, 0.0);
        assert!(!game.message().visible);
        for second in 2..10 {
            WALL.set(second * 1_000_000_000);
            assert!(!game.dialog_expired());
        }
        WALL.set(10_000_000_000);
        assert!(game.dialog_expired());
    }

    #[test]
    fn progress_includes_both_endpoints_and_samples_are_registered() {
        let mut game = banners::Overlay::new();
        assert_eq!(game.loading("Loading", 0.125), "Loading 13%");
        assert_eq!(game.loading_bar().count, 3);
        assert_eq!(game.loading_vertices().len(), 18);
        game.loading("Done", 1.0);
        let bar = game.loading_bar();
        assert_eq!(game.loading_vertices().len(), 126);
        for (x, group) in bar
            .centers
            .iter()
            .zip(game.loading_vertices().as_chunks::<6>().0)
        {
            let r = bar.radius;
            let old = crate::textures::solid(x - r, r, x + r, -r);
            for (next, i) in group.iter().zip([0, 1, 2, 2, 1, 3]) {
                assert_eq!(next.position, old.vertices[i].position);
            }
        }
        assert_eq!(bar.count, 21);
        assert_eq!(bar.centers[0], -0.3);
        assert_eq!(bar.alpha, 1.0);
    }

    #[test]
    fn startup_effects_follow_instrument_order_then_load_the_notice() {
        let bank = samples();
        assert_eq!(bank.len(), 12);
        for (sample, filename) in bank.iter().zip([
            "sounds/drum_bass.ogg",
            "sounds/drum_snare.ogg",
            "sounds/drum_hi-hat.ogg",
            "sounds/drum_tom1.ogg",
            "sounds/drum_cymbal.ogg",
            "sounds/guitar_fail1.ogg",
            "sounds/guitar_fail2.ogg",
            "sounds/guitar_fail3.ogg",
            "sounds/guitar_fail4.ogg",
            "sounds/guitar_fail5.ogg",
            "sounds/guitar_fail6.ogg",
            "notice.ogg",
        ]) {
            assert_eq!(sample.filename, filename);
            assert_eq!(
                sample.name,
                filename.strip_prefix("sounds/").map_or_else(
                    || filename.to_owned(),
                    |s| s.strip_suffix(".ogg").unwrap().replace('_', " ")
                )
            );
        }
    }
    #[test]
    fn screen_input_borrows_typed_bytes_and_separates_global_shortcuts() {
        let game = desktop();
        let text = "歌é".as_bytes();
        let typed = game.screen_input(0x303, 42, 0xffff, 0xC0, text);
        assert!(typed.typed);
        assert!(!typed.pressed && !typed.backspace && !typed.modified);
        assert_eq!(typed.text.as_ptr(), text.as_ptr());
        assert_eq!(typed.text, text);
        let back = game.screen_input(0x300, 42, 0x903, 0xc00, text);
        assert!(back.pressed && back.backspace && back.shift && back.modified && back.alt);
        assert_eq!(back.action, Key::Forward);
        assert!(back.text.is_empty() && !back.typed);
        let release = game.screen_input(0x301, 42, 0x903, 0xc00, text);
        assert!(!release.pressed && !release.backspace && !release.typed);
        assert_eq!(release.action, Key::Forward);
        assert_eq!(
            game.screen_input(0x300, 40, 0x100, 0xc0, &[]).action,
            Key::Fullscreen
        );
        assert_eq!(
            game.screen_input(0x300, 69, 0x80, 0xc0, &[]).action,
            Key::Handled
        );
        assert!(game.take_screenshot());
        assert_eq!(game.screen_input(0x100, 0, 0, 0, &[]).action, Key::Forward);
        assert!(game.finished());
    }
}
