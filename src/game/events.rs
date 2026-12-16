//! All platform inputs for this frame must be routed before navigation.
//! A screen callback may change the next action or the active screen.
use super::{
    Desktop,
    ffi::{FrameHost, Key, PlatformInput, ScreenInput},
};
use crate::{
    graph::AssetResult,
    input::ffi::{Action, KeyPress},
};
use std::pin::Pin;

pub struct EventSource {
    #[cfg(feature = "desktop-sdl")]
    pub(crate) window: crate::display::ffi::WindowState,
    pub(crate) source: Source,
}

pub(crate) enum Source {
    #[cfg(feature = "desktop-sdl")]
    Live(sdl2::EventPump),
    #[cfg(any(test, feature = "native-tests", not(feature = "desktop-sdl")))]
    Recorded(std::vec::IntoIter<PlatformInput>),
}

#[cfg(any(test, feature = "native-tests", not(feature = "desktop-sdl")))]
pub(crate) fn queued_input(events: Vec<PlatformInput>) -> Box<EventSource> {
    Box::new(EventSource {
        #[cfg(feature = "desktop-sdl")]
        window: crate::display::window_state(),
        source: Source::Recorded(events.into_iter()),
    })
}

struct Batch<'a> {
    events: &'a mut EventSource,
    controllers: &'a mut crate::input::ControllerState,
    settings: &'a crate::settings::Registry,
    desktop: &'a Desktop,
}

impl Batch<'_> {
    fn poll(&mut self, time: i64, keys_only: bool) -> AssetResult<PlatformInput> {
        match &mut self.events.source {
            #[cfg(feature = "desktop-sdl")]
            Source::Live(pump) => Ok(crate::sdl::events::poll_input(
                pump,
                &mut self.events.window,
                self.settings,
                self.controllers,
                time,
                keys_only,
            )?),
            #[cfg(any(test, feature = "native-tests", not(feature = "desktop-sdl")))]
            Source::Recorded(events) => {
                let _ = time; // Recorded keys carry their own timestamps.
                Ok(events
                    .find(|e| !keys_only || matches!(e.kind, 0x100 | 0x300 | 0x301))
                    .unwrap_or_default())
            }
        }
    }
}

impl PlatformInput {
    fn key_press(&self) -> Option<KeyPress> {
        let down = match self.kind {
            0x300 => true,
            0x301 => false,
            _ => return None,
        };
        Some(KeyPress {
            scancode: self.code,
            down,
            modifiers: self.modifiers,
            shortcut: self.shortcut,
            time: self.time,
        })
    }

    fn classify<'a>(&'a self, state: &Desktop) -> ScreenInput<'a> {
        let text = if self.kind == 0x303 {
            self.text.split(|&b| b == 0).next().unwrap_or_default()
        } else {
            &[]
        };
        state.screen_input(self.kind, self.code, self.modifiers, self.shortcut, text)
    }
}

impl Desktop {
    // Singing, score entry and song selection react to non-key activity
    // too. Keep forwarding every event on those screens and unknown ones.
    fn keys_only(&self) -> bool {
        matches!(
            self.active
                .get()
                .and_then(|i| self.screens.get(i))
                .map(|s| s.name.as_str()),
            Some("Intro" | "Paths" | "AudioDevices" | "Playlist" | "Practice")
        )
    }
}

pub(super) fn pump(mut host: Pin<&mut FrameHost>, time: i64) -> AssetResult<()> {
    route(&mut host, time)
}

trait EventHost {
    fn batch(&mut self) -> Batch<'_>;
    fn show_setting(&mut self, key: &str) -> AssetResult<()>;
    fn forward(&mut self, event: &ScreenInput<'_>) -> AssetResult<()>;
    fn navigate(&mut self, action: &Action) -> AssetResult<()>;
    fn resize_window(&mut self) -> AssetResult<()>;
}

impl EventHost for Pin<&mut FrameHost> {
    fn batch(&mut self) -> Batch<'_> {
        let input = self.as_mut().input_batch();
        Batch {
            #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
            events: input.events,
            #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
            events: &mut input.system.events,
            controllers: &mut input.performance.controllers,
            #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
            settings: input.settings,
            #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
            settings: crate::settings::desktop_settings(),
            desktop: input.desktop,
        }
    }

    fn show_setting(&mut self, key: &str) -> AssetResult<()> {
        let ui = self.as_mut().feedback();
        Ok(ui.banners.flash_option(ui.settings(), key, ui.labels)?)
    }

    fn forward(&mut self, event: &ScreenInput<'_>) -> AssetResult<()> {
        self.as_mut().with_panel(|panel| panel.input(event))
    }

    fn navigate(&mut self, action: &Action) -> AssetResult<()> {
        self.as_mut().feedback().banners.close_dialog();
        self.as_mut().with_panel(|panel| panel.navigate(action))
    }

    fn resize_window(&mut self) -> AssetResult<()> {
        Ok(self.as_mut().resize()?)
    }
}

fn route(host: &mut impl EventHost, time: i64) -> AssetResult<()> {
    // A single clock sample drives MIDI, repeat timers, joystick motion
    // and keyboard events, even when a screen callback takes a long time.
    let mut batch = host.batch();
    batch.controllers.poll(time)?;
    let keys_only = batch.desktop.keys_only();
    loop {
        let raw = batch.poll(time, keys_only)?;
        if !raw.present {
            break;
        }
        if let Some(key) = raw.key_press() {
            // Only read the preferences at the start of a chord. Releases
            // reach the keyboard even when a screen ignores key-up events.
            let router = batch.controllers.router();
            let modes = if router.needs_modes() {
                batch.settings.keyboard_modes()?
            } else {
                Default::default()
            };
            router.dispatch_key(key, modes)?;
            if keys_only && !key.down {
                continue;
            }
        }
        let input = raw.classify(batch.desktop);
        match input.action {
            Key::Fullscreen => {
                let binding = batch.settings.setting("graphic/fullscreen");
                let mut item = binding.edit();
                let enabled = item.flag()?;
                item.set_flag(!enabled)?;
            }
            Key::Forward => {
                host.forward(&input)?;
                batch = host.batch();
            }
            _ => {}
        }
    }

    // Drop the queue borrow before calling a screen. A callback can
    // change the active screen and queue more actions in the same frame.
    while let Some(action) = batch.controllers.router().pop_action() {
        if let Some((key, direction)) = batch.desktop.volume(action.button) {
            batch.settings.setting(key).edit().change(direction);
            host.show_setting(key)?;
        } else {
            host.navigate(&action)?;
        }
        batch = host.batch();
    }

    host.resize_window()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        game::{desktop, ffi::Key},
        input::ControllerState,
        settings::Registry,
    };

    #[test]
    fn shortcuts_precede_screen_text_and_navigation_follows_all_input() {
        use crate::{
            input::ffi::NavButton,
            settings::{blank_item, registry},
        };
        struct Host {
            desktop: Box<Desktop>,
            settings: Box<Registry>,
            controllers: ControllerState,
            events: Box<EventSource>,
            calls: Vec<&'static str>,
        }
        impl EventHost for Host {
            fn batch(&mut self) -> Batch<'_> {
                Batch {
                    desktop: &self.desktop,
                    settings: &self.settings,
                    controllers: &mut self.controllers,
                    events: &mut self.events,
                }
            }
            fn forward(&mut self, event: &ScreenInput<'_>) -> AssetResult<()> {
                if event.typed {
                    assert!(self.settings.setting("graphic/fullscreen").get().flag()?);
                    assert_eq!(event.text, b"ok");
                    self.calls.push("text");
                }
                Ok(())
            }
            fn show_setting(&mut self, key: &str) -> AssetResult<()> {
                assert!(
                    matches!(&self.events.source, Source::Recorded(events) if events.len() == 0)
                );
                assert_eq!(key, "audio/preview_volume");
                assert_eq!(self.settings.setting(key).get().count()?, 65);
                self.calls.push("volume");
                Ok(())
            }
            fn navigate(&mut self, action: &Action) -> AssetResult<()> {
                assert_eq!(action.button, NavButton::START);
                assert_eq!(action.time, 123);
                self.calls.push("start");
                Ok(())
            }
            fn resize_window(&mut self) -> AssetResult<()> {
                self.calls.push("resize");
                Ok(())
            }
        }

        let mut desktop = desktop();
        desktop.register_screen("Songs".into(), None);
        desktop.activate("Songs").unwrap();
        desktop.update_screen().unwrap();
        let mut settings = registry();
        for name in [
            "graphic/fullscreen",
            "game/keyboard_guitar",
            "game/keyboard_keytar",
            "game/keyboard_drumkit",
            "game/keyboard_dancepad",
        ] {
            *settings.setup_item(name.into()) = blank_item("bool");
        }
        let volume = settings.setup_item("audio/preview_volume".into());
        *volume = blank_item("uint");
        volume.bounds.maximum = 100.0;
        volume.bounds.step = 5.0;
        volume.set_count(70).unwrap();
        let event = |kind, code, modifiers| PlatformInput {
            present: true,
            kind,
            code,
            modifiers,
            shortcut: 0x40,
            time: 123,
            ..Default::default()
        };
        let mut text = event(0x303, 0, 0);
        text.text[..2].copy_from_slice(b"ok");
        let events = vec![
            event(0x300, 68, 0),
            event(0x301, 68, 0),
            event(0x300, 70, 0),
            event(0x301, 70, 0),
            text,
            event(0x300, 81, 0x40),
            event(0x301, 81, 0),
            event(0x300, 40, 0),
        ];
        let mut host = Host {
            desktop,
            settings,
            controllers: ControllerState::default(),
            events: queued_input(events),
            calls: vec![],
        };
        route(&mut host, 124).unwrap();
        assert_eq!(host.calls, ["text", "volume", "start", "resize"]);
        assert!(host.desktop.take_screenshot());
    }

    #[test]
    fn score_entry_and_singing_still_receive_pointer_and_release_events() {
        let mut state = desktop();
        assert!(!state.keys_only());
        for name in ["Intro", "Players", "Sing", "Songs", "Paths", "Other"] {
            state.register_screen(name.to_owned(), None);
            state.activate(name).unwrap();
            state.update_screen().unwrap();
            assert_eq!(state.keys_only(), matches!(name, "Intro" | "Paths"));
        }
    }

    #[test]
    fn typed_bytes_end_at_the_first_terminator_and_do_not_leak_into_the_next_key() {
        let state = desktop();
        let mut raw = PlatformInput {
            present: true,
            kind: 0x303,
            ..Default::default()
        };
        raw.text[..7].copy_from_slice(b"\xc3\xa9\0prev");
        let typed = raw.classify(&state);
        assert!(typed.typed);
        assert_eq!(typed.text, "é".as_bytes());
        raw.kind = 0x300;
        raw.code = 69;
        raw.modifiers = 0x400;
        raw.shortcut = 0xc00;
        let key = raw.classify(&state);
        assert_eq!(key.action, Key::Handled);
        assert!(key.text.is_empty());
        assert!(state.take_screenshot());
    }
}

#[test]
fn the_controller_sees_releases_and_the_platform_timestamp_before_screen_filtering() {
    let mut event = PlatformInput {
        present: true,
        kind: 0x300,
        code: 81,
        modifiers: 0x40,
        shortcut: 0x40,
        time: 23_000_001,
        ..Default::default()
    };
    let mut router = crate::input::router();
    for kind in [0x300, 0x300, 0x301] {
        event.kind = kind;
        let key = event.key_press().unwrap();
        assert_eq!(key.down, kind == 0x300);
        router.dispatch_key(key, Default::default()).unwrap();
    }
    let nav = router.pop_action().unwrap();
    assert_eq!(nav.button, crate::input::ffi::NavButton::VOLUME_DOWN);
    assert_eq!(nav.time, event.time);
    assert!(router.pop_action().is_none());
    event.kind = 0x303;
    assert!(event.key_press().is_none());
}
