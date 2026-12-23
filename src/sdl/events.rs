//! Poll on the window thread. Window changes and joystick input must be
//! delivered before the same event can cancel an automatic join.
use crate::{
    cli::Diagnostic,
    display::types::{WindowAction, WindowState},
    game::types::PlatformInput,
    input::{
        ControllerState,
        types::{JoyEvent, JoyKind},
    },
};
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Mod,
};

const _: () = {
    assert!(Mod::LCTRLMOD.bits() | Mod::RCTRLMOD.bits() == 0xc0);
    assert!(Mod::LGUIMOD.bits() | Mod::RGUIMOD.bits() == 0xc00);
};

fn joystick(event: &Event) -> Option<JoyEvent> {
    let (kind, id, index, value) = match *event {
        Event::JoyButtonDown {
            which, button_idx, ..
        } => (JoyKind::Press, which, button_idx, 1),
        Event::JoyButtonUp {
            which, button_idx, ..
        } => (JoyKind::Release, which, button_idx, 0),
        Event::JoyAxisMotion {
            which,
            axis_idx,
            value,
            ..
        } => (JoyKind::Axis, which, axis_idx, value),
        Event::JoyHatMotion {
            which,
            hat_idx,
            state,
            ..
        } => (JoyKind::Hat, which, hat_idx, i16::from(state.to_raw())),
        _ => return None,
    };
    Some(JoyEvent {
        kind,
        instance: id as i32,
        index,
        value,
    })
}

fn translate(event: Event, time: i64) -> PlatformInput {
    let mut input = PlatformInput {
        present: true,
        ..PlatformInput::default()
    };
    match event {
        Event::Quit { .. } => input.kind = 0x100,
        Event::KeyDown {
            scancode, keymod, ..
        }
        | Event::KeyUp {
            scancode, keymod, ..
        } => {
            input.kind = if matches!(event, Event::KeyDown { .. }) {
                0x300
            } else {
                0x301
            };
            input.repeat = matches!(event, Event::KeyDown { repeat: true, .. });
            input.code = scancode.map_or(0, |key| key as u32);
            input.modifiers = keymod.bits();
            input.shortcut = crate::platform::defaults().modifier;
            input.time = time;
        }
        Event::TextInput { text, .. } => {
            input.kind = 0x303;
            let bytes = text.as_bytes();
            let len = bytes.len().min(input.text.len());
            input.text[..len].copy_from_slice(&bytes[..len]);
        }
        // Other activity is forwarded without a key or text payload.
        _ => (),
    }
    input
}

fn window_event(
    state: &mut WindowState,
    settings: &crate::settings::Registry,
    event: WindowEvent,
) -> Result<(), Box<dyn std::error::Error>> {
    use WindowEvent as W;
    let id = match event {
        W::Shown => 1,
        W::Moved(..) => 4,
        W::Resized(..) => 5,
        W::SizeChanged(..) => 6,
        W::Maximized => 8,
        W::Restored => 9,
        _ => return Ok(()),
    };
    match state.event(id, cfg!(target_os = "macos")) {
        WindowAction::SavePosition => {
            if let W::Moved(x, y) = event {
                settings
                    .setting("graphic/window_pos_x")
                    .edit()
                    .set_integer(x)?;
                settings
                    .setting("graphic/window_pos_y")
                    .edit()
                    .set_integer(y)?;
            }
        }
        WindowAction::Maximize => settings
            .setting("graphic/fullscreen")
            .edit()
            .set_flag(true)?,
        WindowAction::Restore => settings
            .setting("graphic/fullscreen")
            .edit()
            .set_flag(false)?,
        WindowAction::Ignore => (),
    }
    Ok(())
}

pub(crate) fn poll_input(
    pump: &mut sdl2::EventPump,
    state: &mut WindowState,
    settings: &crate::settings::Registry,
    controls: &mut ControllerState,
    keys_only: bool,
) -> Result<PlatformInput, String> {
    while let Some(event) = pump.poll_event() {
        let time = crate::animation::event_ticks(
            crate::animation::steady_ticks(),
            super::System::ticks(),
            event.get_timestamp(),
        );
        if let Some(joy) = joystick(&event) {
            controls.joystick(joy, time)?;
        } else if let Event::Window { win_event, .. } = event {
            window_event(state, settings, win_event).map_err(|e| e.to_string())?;
        }
        if !keys_only
            || matches!(
                event,
                Event::Quit { .. } | Event::KeyDown { .. } | Event::KeyUp { .. }
            )
        {
            return Ok(translate(event, time));
        }
    }
    Ok(PlatformInput::default())
}

pub(crate) fn diagnostic(event: Option<Event>) -> Diagnostic {
    match event {
        None => Diagnostic::Idle,
        Some(Event::Quit { .. }) => Diagnostic::Close,
        Some(Event::KeyDown {
            scancode, keymod, ..
        }) => {
            let (code, name) = scancode.map_or((0, ""), |key| (key as i32, key.name()));
            Diagnostic::key(code, name, keymod.bits())
        }
        Some(event) => joystick(&event).map_or(Diagnostic::Ignore, Diagnostic::Joystick),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdl2::{
        joystick::HatState,
        keyboard::{Mod, Scancode},
    };

    #[test]
    fn key_repeats_keep_modifiers_and_use_the_game_clock() {
        let modifiers = Mod::LCTRLMOD | Mod::RALTMOD | Mod::CAPSMOD;
        let key = Event::KeyDown {
            timestamp: 124,
            window_id: 0,
            keycode: None,
            scancode: Some(Scancode::KpEnter),
            keymod: modifiers,
            repeat: true,
        };
        let down = translate(key, 445566);
        assert!(down.present && down.repeat);
        assert_eq!(down.kind, 0x300);
        assert_eq!(down.code, 88);
        assert_eq!(down.time, 445566);
        assert_eq!(down.modifiers, modifiers.bits());
        assert_eq!(down.shortcut, crate::platform::defaults().modifier);
        let release = Event::KeyUp {
            timestamp: 125,
            window_id: 0,
            keycode: None,
            scancode: None,
            keymod: Mod::NOMOD,
            repeat: false,
        };
        let up = translate(release, 778899);
        assert_eq!((up.kind, up.code, up.time), (0x301, 0, 778899));
    }

    #[test]
    fn unicode_input_and_non_keyboard_activity_reach_the_screen() {
        let raw = translate(
            Event::TextInput {
                timestamp: 0,
                window_id: 1,
                text: "Hé日".into(),
            },
            54,
        );
        assert_eq!(raw.kind, 0x303);
        assert_eq!(&raw.text[..7], "Hé日\0".as_bytes());
        let moved = translate(
            Event::Window {
                timestamp: 0,
                window_id: 1,
                win_event: WindowEvent::Moved(-14, 8),
            },
            100,
        );
        assert!(moved.present);
        assert_eq!(moved.code, 0);
        assert_eq!(translate(Event::Quit { timestamp: 1 }, 0).kind, 0x100);
    }

    #[test]
    fn joystick_instances_keep_signed_axes_and_diagonal_hat_masks() {
        let event = joystick(&Event::JoyHatMotion {
            timestamp: 0,
            which: 42,
            hat_idx: 1,
            state: HatState::LeftUp,
        })
        .unwrap();
        assert_eq!((event.instance, event.index, event.value), (42, 1, 9));
        let axis = joystick(&Event::JoyAxisMotion {
            timestamp: 0,
            which: 77,
            axis_idx: 4,
            value: i16::MIN,
        })
        .unwrap();
        assert_eq!((axis.instance, axis.index, axis.value), (77, 4, i16::MIN));
        let release = joystick(&Event::JoyButtonUp {
            timestamp: 0,
            which: 78,
            button_idx: 14,
        })
        .unwrap();
        assert_eq!(
            (release.instance, release.index, release.value),
            (78, 14, 0)
        );
    }
}

#[cfg(test)]
#[test]
fn diagnostic_sequence_preserves_axis_filter_across_swaps_and_exits_on_escape() {
    use crate::cli::types::JoystickTest;
    use sdl2::keyboard::{Mod, Scancode};
    let axis = || Event::JoyAxisMotion {
        timestamp: 0,
        which: 12,
        axis_idx: 1,
        value: i16::MIN,
    };
    let key = |scancode| Event::KeyDown {
        timestamp: 0,
        window_id: 0,
        keycode: None,
        scancode: Some(scancode),
        keymod: Mod::LCTRLMOD,
        repeat: false,
    };
    let mut tester = JoystickTest::default();
    let mut output = Vec::new();
    for frame in [
        vec![axis(), key(Scancode::A)],
        vec![axis(), key(Scancode::Escape), key(Scancode::B)],
    ] {
        let mut events = frame.into_iter();
        if !tester.drain(
            || diagnostic(events.next()),
            |line| output.push(line.to_owned()),
        ) {
            break;
        }
        output.push("swap".into());
    }
    assert_eq!(
        output,
        [
            "Joy ID=12, axis=1, value=-32768.\n",
            "Keyboard key=4(A), modifier=CTRL.\n",
            "swap"
        ]
    );
}
