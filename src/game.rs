//! Global screen transitions, shortcuts, loading progress and notifications.
use crate::{
    animation::Animation,
    input::{
        Router,
        ffi::{Action, NavButton},
    },
};
use std::cell::{Cell, RefCell};
#[cfg(feature = "desktop-sdl")]
mod session;
#[cfg(feature = "desktop-sdl")]
pub(crate) use session::{diagnostic_window, open_game};
mod views;
use views::View;
mod events;
pub(crate) use events::EventSource;
pub(crate) use events::Source;
#[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
pub(crate) use events::queued_input;
mod frames;
pub(crate) use frames::run;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "desktop")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/graph.rs.h");
        include!("introhost.hh");
        #[namespace = "menus"]
        type PanelHost = crate::menu::ffi::PanelHost;
        #[namespace = "menus"]
        type Performance = crate::menu::Performance;
        include!("performous-core/src/settings.rs.h");
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        #[namespace = "settings"]
        type Item = crate::settings::ffi::Item;
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Key {
        Forward,
        Fullscreen,
        Handled,
    }
    #[cfg(feature = "desktop-sdl")]
    struct Drawing<'a> {
        target: Pin<&'a mut RenderTarget>,
        desktop: &'a Desktop,
        painter: &'a Painter,
    }
    struct Feedback<'a> {
        banners: &'a mut Banners,
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        settings: &'a Registry,
        labels: &'a Labels,
    }
    struct InputBatch<'a> {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        events: &'a mut EventSource,
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        system: &'a mut System,
        performance: &'a mut Performance,
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        settings: &'a Registry,
        desktop: &'a Desktop,
    }
    #[derive(Debug, Default)]
    struct PlatformInput {
        present: bool,
        kind: u32,
        code: u32,
        modifiers: u16,
        shortcut: u16,
        text: [u8; 32],
        time: i64,
    }
    /// The text borrows the current input buffer only during screen dispatch.
    #[derive(Debug)]
    struct ScreenInput<'a> {
        action: Key,
        pressed: bool,
        typed: bool,
        code: u32,
        modified: bool,
        alt: bool,
        shift: bool,
        backspace: bool,
        text: &'a [u8],
    }
    #[derive(Debug, Default)]
    struct Loading {
        count: usize,
        centers: [f32; 21],
        radius: f32,
        alpha: f32,
    }
    #[derive(Debug, Default)]
    struct Flash {
        visible: bool,
        alpha: f32,
    }
    #[derive(Debug)]
    struct DialogLayout {
        height: f32,
        right: f32,
        top: f32,
        text_right: f32,
        text_top: f32,
    }
    // SAFETY: run owns the pinned host on the SDL thread, from startup
    // through the last save. Only that thread accesses the desktop during
    // input, with the browser locked. The runtime borrow ends before any
    // further callback. No callback retains a Rust borrow.
    unsafe extern "C++" {
        include!("framehost.hh");
        #[namespace = "library"]
        type Progress = crate::library::Progress;
        type FrameHost;
        #[cfg(feature = "desktop-sdl")]
        #[namespace = "display"]
        type RenderTarget = crate::display::ffi::RenderTarget;
        #[cfg(feature = "desktop-sdl")]
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        #[namespace = "desktop_sdl"]
        type System = crate::sdl::System;
        fn library_progress(self: &FrameHost) -> &Progress;
        fn feedback(self: Pin<&mut FrameHost>) -> Feedback<'_>;
        #[cfg(feature = "desktop-sdl")]
        fn drawing(self: Pin<&mut FrameHost>) -> Drawing<'_>;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        fn scripted_draw(self: Pin<&mut FrameHost>, layer: Layer) -> Result<bool>;
        fn make_panels(self: Pin<&mut FrameHost>) -> UniquePtr<PanelHost>;
        fn views(self: &FrameHost) -> &Desktop;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        fn screenshot(self: Pin<&mut FrameHost>) -> Result<()>;
        fn ready(self: Pin<&mut FrameHost>);
        fn stop(self: Pin<&mut FrameHost>);
        #[cfg(feature = "native-tests")]
        fn begin_frame(self: Pin<&mut FrameHost>);
        fn sync_gpu(self: Pin<&mut FrameHost>);
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        fn swap(self: Pin<&mut FrameHost>);
        fn runtime(self: Pin<&mut FrameHost>) -> &mut Desktop;
        fn input_batch(self: Pin<&mut FrameHost>) -> InputBatch<'_>;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        fn resize(self: Pin<&mut FrameHost>) -> Result<()>;
    }

    impl UniquePtr<FrameHost> {}
    impl Box<BannerArt> {}

    #[repr(u8)]
    #[derive(PartialEq, Eq)]
    enum Layer {
        Screen,
        Loading,
        Notifications,
    }

    extern "Rust" {
        #[derive(ExternType)]
        type Banners;
        #[derive(ExternType)]
        type BannerArt;
        fn banners() -> Box<Banners>;
        fn current_text(self: &Banners) -> &[u8];

        #[derive(ExternType)]
        type Desktop;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[derive(ExternType)]
        type EventSource;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        fn queued_input(events: Vec<PlatformInput>) -> Box<EventSource>;
        fn desktop() -> Box<Desktop>;
        fn reload_screen(self: &Desktop) -> Result<()>;
        fn find(self: &Desktop, name: &str) -> Result<usize>;
        fn activate(self: &Desktop, name: &str) -> Result<()>;
        fn finish(self: &Desktop);
        fn has_stage(self: &Desktop) -> Result<bool>;
    }
}
use ffi::*;

impl<'a> Feedback<'a> {
    fn settings(&self) -> &'a crate::settings::Registry {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        return self.settings;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        crate::settings::desktop_settings()
    }
}

mod banners;
pub use banners::{BannerArt, Banners, Notification, banners, notification};

struct RegisteredScreen {
    name: String,
    view: Option<RefCell<View>>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Transition {
    Leave(usize),
    Enter(usize),
}

pub struct Desktop {
    pub(crate) camera_enabled: bool,
    screens: Vec<RegisteredScreen>,
    // Drop all screen state before the native resources it uses.
    panels: RefCell<cxx::UniquePtr<PanelHost>>,
    pending: Cell<Option<usize>>,
    active: Cell<Option<usize>>,
    finished: Cell<bool>,
    screenshot: Cell<bool>,
}

pub fn desktop() -> Box<Desktop> {
    Box::new(Desktop {
        camera_enabled: false,
        screens: Vec::new(),
        panels: RefCell::new(cxx::UniquePtr::null()),
        pending: Cell::new(None),
        active: Cell::new(None),
        finished: Cell::new(false),
        screenshot: Cell::new(false),
    })
}

impl Desktop {
    fn register_screen(&mut self, name: String, view: Option<View>) -> bool {
        if self.screens.iter().any(|entry| entry.name == name) {
            return false;
        }
        self.screens.push(RegisteredScreen {
            name,
            view: view.map(RefCell::new),
        });
        true
    }

    fn screen(&self, index: usize) -> Option<&RegisteredScreen> {
        self.screens.get(index)
    }

    fn current_screen(&self) -> Option<&RegisteredScreen> {
        self.active.get().and_then(|index| self.screen(index))
    }

    pub fn has_stage(&self) -> Result<bool, String> {
        Ok(self.screens[self.find("Sing")?].view.is_some())
    }

    pub fn find(&self, name: &str) -> Result<usize, String> {
        self.screens
            .iter()
            .position(|entry| entry.name == name)
            .ok_or_else(|| format!("Screen {name} does not exist"))
    }

    pub fn practice(
        &self,
        router: &mut Router,
        output: &crate::playback::Output,
        event: &Action,
    ) -> Result<(), String> {
        use crate::menu::{ffi::Action as MenuAction, practice_action};
        match practice_action(event.button) {
            MenuAction::ReturnHome => self.activate("Intro")?,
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
        Ok(())
    }

    pub fn activate(&self, name: &str) -> Result<(), String> {
        self.pending.set(Some(self.find(name)?));
        Ok(())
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

    fn update_screen(&self) -> crate::graph::AssetResult<()> {
        self.transition(|state, change| match change {
            Transition::Leave(index) => state.leave_screen(index),
            Transition::Enter(index) => state.enter_screen(index),
        })
    }

    pub fn finish(&self) {
        self.finished.set(true);
    }
    pub fn finished(&self) -> bool {
        self.finished.get()
    }

    /// Controllers see every event first. Screens still receive releases,
    /// pointer motion and quit events so any activity can cancel auto-join.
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
            typed,
            code: if pressed { code } else { 0 },
            modified: pressed && modifiers & shortcut != 0,
            alt: pressed && modifiers & 0x300 != 0,
            shift: pressed && modifiers & 3 != 0,
            backspace: pressed && code == 42,
            text: if typed { text } else { &[] },
        }
    }

    fn key(&self, code: u32, modifiers: u16, shortcut: u16) -> Key {
        const CTRL: u16 = 0xc0;
        const ALT: u16 = 0x300;
        const GUI: u16 = 0xc00;
        match code {
            40 | 88 if modifiers & ALT != 0 => Key::Fullscreen,
            9 if modifiers & CTRL != 0 && modifiers & GUI != 0 => Key::Fullscreen,
            68 => Key::Fullscreen,
            70 | 69 if code == 70 || modifiers & shortcut != 0 => {
                self.screenshot.set(true);
                Key::Handled
            }
            61 if modifiers & ALT != 0 => {
                self.finish();
                Key::Handled
            }
            _ => Key::Forward,
        }
    }

    pub fn take_screenshot(&self) -> bool {
        self.screenshot.take()
    }

    fn volume(&self, button: NavButton) -> Option<(&'static str, i32)> {
        let direction = match button {
            NavButton::VOLUME_UP => 1,
            NavButton::VOLUME_DOWN => -1,
            _ => return None,
        };
        let screen = self
            .active
            .get()
            .and_then(|i| self.screens.get(i))
            .map(|entry| entry.name.as_str());
        let key = if matches!(screen, Some("Sing" | "Practice")) {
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

pub fn next_practice_sample(claim: &mut crate::input::ffi::Claim) -> &'static str {
    while let Some(event) = claim.events.next_event() {
        let sample = practice_sample(claim.device, event.button, event.value);
        if !sample.is_empty() {
            return sample;
        }
    }
    ""
}

pub fn practice_sample(
    device: crate::input::ffi::DevType,
    button: u32,
    value: f64,
) -> &'static str {
    if device == crate::input::ffi::DevType::DRUMS && value != 0.0 {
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

    #[test]
    fn practice_claims_hits_while_pausing_and_leaving_the_screen() {
        use crate::input::{
            self,
            ffi::{DevType, NavMenu},
        };
        let mut game = desktop();
        game.register_screen("Intro".into(), None);
        let mut router = input::router();
        router.enable_devices(true);
        let output = crate::playback::output();
        output.pause(false);
        let mut hit = input::joystick_button(7, 0, true, 0);
        hit.device = DevType::DRUMS;
        hit.button = 0x201;
        let mut event = Action {
            source: hit.source,
            device: hit.device,
            button: NavButton::PAUSE,
            menu: NavMenu::NONE,
            time: 0,
            repeat: 0,
        };
        assert!(router.direct(&mut hit));
        game.practice(&mut router, &output, &event).unwrap();
        assert!(output.paused());
        assert!(!router.can_claim(hit.source.key()));
        event.button = NavButton::START;
        hit.value = 0.;
        assert!(router.direct(&mut hit));
        game.practice(&mut router, &output, &event).unwrap();
        assert!(!router.can_claim(hit.source.key()));
        assert_eq!(game.pending.get(), Some(0));
    }

    #[test]
    fn practice_keeps_drum_hit_order_and_consumes_releases() {
        use crate::input::{self, ffi::DevType};
        let mut event = input::joystick_button(7, 0, true, 0);
        let mut claim = input::ffi::Claim {
            source: event.source,
            device: DevType::DRUMS,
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
        claim.device = DevType::GUITAR;
        event.value = 1.;
        claim.events.push(event);
        assert_eq!(next_practice_sample(&mut claim), "");
        assert!(claim.events.next_event().is_none());
    }

    #[test]
    fn transitions_consume_one_request_even_when_both_views_queue_another() {
        let mut game = desktop();
        for name in ["Intro", "Songs", "Sing"] {
            game.register_screen(name.to_owned(), None);
        }
        game.activate("Intro").unwrap();
        let mut events = vec![];
        for _ in 0..4 {
            game.transition(|state, change| {
                events.push(change);
                match change {
                    Transition::Leave(index) => {
                        assert_eq!(state.active.get(), Some(index));
                        if index == 0 {
                            state.activate("Intro")?;
                        }
                    }
                    Transition::Enter(index) => {
                        assert!(state.active.get().is_none());
                        match index {
                            0 => state.activate("Songs")?,
                            1 => state.activate("Sing")?,
                            _ => {}
                        }
                    }
                }
                Ok(())
            })
            .unwrap();
        }
        use Transition::{Enter, Leave};
        assert_eq!(events, [Enter(0), Leave(0), Enter(1), Leave(1), Enter(2)]);
        assert_eq!(game.active.get(), Some(2));
    }

    #[test]
    fn transition_failure_preserves_the_last_completed_boundary() {
        let mut game = desktop();
        game.register_screen("Songs".to_owned(), None);
        game.activate("Songs").unwrap();
        game.update_screen().unwrap();
        game.activate("Songs").unwrap();
        let error = game.transition(|_, _| Err("leave".into())).unwrap_err();
        assert_eq!(error.to_string(), "leave");
        assert!(game.active.get().is_some());
        game.activate("Songs").unwrap();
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
        let mut game = desktop();
        assert!(game.register_screen("Songs".into(), None));
        assert_eq!(game.has_stage().unwrap_err(), "Screen Sing does not exist");
        assert!(game.register_screen("Sing".into(), None));
        assert!(!game.has_stage().unwrap());
        assert!(!game.register_screen("Sing".into(), None));
        game.activate("Sing").unwrap();
        assert!(game.activate("Unknown").is_err());
        assert_eq!(game.pending.get(), Some(1));
        assert!(game.active.get().is_none());
        game.update_screen().unwrap();
        assert_eq!(game.active.get(), Some(1));
        assert!(std::ptr::eq(
            game.current_screen().unwrap(),
            game.screen(1).unwrap()
        ));
        assert_eq!(
            game.volume(NavButton::VOLUME_DOWN),
            Some(("audio/music_volume", -1))
        );
        game.activate("Songs").unwrap();
        game.update_screen().unwrap();
        assert_eq!(
            game.volume(NavButton::VOLUME_UP),
            Some(("audio/preview_volume", 1))
        );
        assert!(game.pending.get().is_none());
    }

    #[test]
    fn screen_can_request_a_transition_and_finish_while_its_slot_is_borrowed() {
        let mut game = desktop();
        game.register_screen("Songs".into(), None);
        game.register_screen("Sing".into(), None);
        let callback = &*game;
        let view = callback.screen(0).unwrap();
        callback.activate("Sing").unwrap();
        callback.finish();
        assert!(callback.finished());
        assert!(std::ptr::eq(view, callback.screen(0).unwrap()));
        assert_eq!(game.pending.get(), Some(1));
    }

    #[test]
    fn duplicate_screen_keeps_the_first_owner_and_slot() {
        let mut game = desktop();
        assert!(game.register_screen("Songs".into(), None));
        let first = std::ptr::from_ref(game.screen(0).unwrap());
        assert!(!game.register_screen("Songs".into(), None));
        assert_eq!(
            first,
            std::ptr::from_ref(game.screen(game.find("Songs").unwrap()).unwrap())
        );
        assert!(game.register_screen("Practice".into(), None));
        assert_eq!(game.find("Practice").unwrap(), 1);
        assert!(game.screen(2).is_none());
        assert!(game.current_screen().is_none());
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
        let mut panel = notification();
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
            .zip(game.loading_vertices().chunks_exact(6))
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
