use super::*;
use sdl2::keyboard::Scancode;

#[derive(Debug)]
pub struct Key {
    pub device: DevType,
    pub button: u32,
    pub message: String,
}

impl Router {
    pub fn needs_modes(&self) -> bool {
        self.devices.enabled && self.keyboard.idle()
    }

    pub fn key_event(&mut self, press: KeyPress, mut modes: Modes) -> KeyResult {
        if !self.devices.enabled {
            modes = Modes::default();
        }
        let key = self.keyboard.resolve(press, modes);
        // The router publishes the state of the logical button. Releasing
        // one alias leaves it down while any other physical key holds it.
        let held = press.down
            || self
                .keyboard
                .pressed
                .values()
                .any(|&binding| binding == (key.device, key.button));
        let mut event = InputEvent {
            source: Source {
                kind: SourceType::Keyboard,
                device: 0,
                channel: key.device as u32,
            },
            device: key.device,
            hw: press.scancode,
            button: key.button,
            nav: NavButton::None,
            value: f64::from(held),
            time: press.time,
        };
        // A held SDL key is still consumed even if no value changed.
        let changed = self.direct(&mut event);
        KeyResult {
            event,
            message: key.message,
            changed,
        }
    }
}

#[derive(Default)]
pub struct Keyboard {
    pressed: BTreeMap<u32, (DevType, u32)>,
    modes: Option<Modes>,
    modifiers: u16,
}

pub fn keyboard() -> Box<Keyboard> {
    Box::default()
}

impl Keyboard {
    pub fn idle(&self) -> bool {
        self.pressed.is_empty()
    }

    fn set_modes(&mut self, next: Modes) -> String {
        let old = self.modes.replace(next);
        let mut message = String::new();
        for (name, previous, current) in [
            ("guitar", old.is_some_and(|m| m.guitar), next.guitar),
            ("keytar", old.is_some_and(|m| m.keytar), next.keytar),
            ("drumkit", old.is_some_and(|m| m.drumkit), next.drumkit),
            ("dancepad", old.is_some_and(|m| m.dancepad), next.dancepad),
        ] {
            if !next.enabled && previous {
                return " all instruments disabled.".into();
            }
            if previous != current {
                message.push(' ');
                message.push_str(name);
                message.push_str(if current { " enabled." } else { " disabled." });
            }
        }
        message
    }

    pub fn key(
        &mut self,
        scancode: u32,
        down: bool,
        modifiers: u16,
        shortcut: u16,
        modes: Modes,
    ) -> Key {
        self.resolve(
            KeyPress {
                scancode,
                logical: None,
                down,
                modifiers,
                shortcut,
                time: 0,
            },
            modes,
        )
    }

    fn resolve(&mut self, press: KeyPress, modes: Modes) -> Key {
        let KeyPress {
            scancode,
            logical,
            down,
            modifiers,
            shortcut,
            ..
        } = press;
        let code = logical.unwrap_or(scancode);
        // Freeze both the modifiers and the layout across a chord, including
        // the final release, even if a screen switch disables instruments.
        let mut message = String::new();
        if self.idle() {
            const LEFT_ALT: u16 = 0x0100;
            self.modifiers = modifiers & (shortcut | LEFT_ALT);
            message = self.set_modes(modes);
        }
        let (device, button) = if self.modifiers == 0 {
            self.modes
                .and_then(|m| m.instrument(scancode))
                .unwrap_or_else(|| (DevType::Generic, navigation(code)))
        } else if self.modifiers & !shortcut == 0 {
            // Either side of Ctrl (Command on macOS) is enough. Exclude Alt chords.
            (
                DevType::Generic,
                match Scancode::from_i32(code as i32) {
                    Some(Scancode::Up) => GENERIC_VOLUME_UP,
                    Some(Scancode::Down) => GENERIC_VOLUME_DOWN,
                    Some(Scancode::P) => GENERIC_PAUSE,
                    _ => GENERIC_UNASSIGNED,
                },
            )
        } else {
            (DevType::Generic, GENERIC_UNASSIGNED)
        };
        let (device, button) = if down {
            if button != GENERIC_UNASSIGNED {
                self.pressed.insert(scancode, (device, button));
            }
            (device, button)
        } else {
            self.pressed.remove(&scancode).unwrap_or((device, button))
        };
        Key {
            device,
            button,
            message,
        }
    }
}

impl Modes {
    fn instrument(self, code: u32) -> Option<(DevType, u32)> {
        if !self.enabled {
            return None;
        }
        let key = Scancode::from_i32(code as i32)?;
        if self.guitar {
            let button = match key {
                Scancode::Backspace => GUITAR_WHAMMY,
                Scancode::Backslash | Scancode::Slash => GUITAR_GODMODE,
                Scancode::RShift => GUITAR_PICK_UP,
                Scancode::Return | Scancode::KpEnter => GUITAR_PICK_DOWN,
                Scancode::F1 | Scancode::Num1 | Scancode::Z => GUITAR_GREEN,
                Scancode::F2 | Scancode::Num2 | Scancode::X => GUITAR_RED,
                Scancode::F3 | Scancode::Num3 | Scancode::C => GUITAR_YELLOW,
                Scancode::F4 | Scancode::Num4 | Scancode::V => GUITAR_BLUE,
                Scancode::F5 | Scancode::Num5 | Scancode::B => GUITAR_ORANGE,
                _ => GENERIC_UNASSIGNED,
            };
            if button != GENERIC_UNASSIGNED {
                return Some((DevType::Guitar, button));
            }
        }
        if self.keytar && (Scancode::F7 as u32..=Scancode::F12 as u32).contains(&code) {
            return Some((DevType::Keytar, code - Scancode::F7 as u32));
        }
        if self.drumkit {
            let button = match key {
                Scancode::Num8 => DRUMS_YELLOW_CYMBAL,
                Scancode::Num9 => DRUMS_BLUE_CYMBAL,
                Scancode::Num0 => DRUMS_GREEN_CYMBAL,
                Scancode::U => DRUMS_RED,
                Scancode::I => DRUMS_YELLOW_TOM,
                Scancode::O => DRUMS_BLUE_TOM,
                Scancode::P => DRUMS_GREEN_TOM,
                Scancode::Space => DRUMS_KICK,
                _ => GENERIC_UNASSIGNED,
            };
            if button != GENERIC_UNASSIGNED {
                return Some((DevType::Drums, button));
            }
        }
        if self.dancepad {
            let button = match key {
                Scancode::Left | Scancode::Kp4 => DANCEPAD_LEFT,
                Scancode::Down | Scancode::Kp2 | Scancode::Kp5 => DANCEPAD_DOWN,
                Scancode::Up | Scancode::Kp8 => DANCEPAD_UP,
                Scancode::Right | Scancode::Kp6 => DANCEPAD_RIGHT,
                Scancode::Kp1 => DANCEPAD_DOWN_LEFT,
                Scancode::Kp3 => DANCEPAD_DOWN_RIGHT,
                Scancode::Kp7 => DANCEPAD_UP_LEFT,
                Scancode::Kp9 => DANCEPAD_UP_RIGHT,
                _ => return None,
            };
            return Some((DevType::DancePad, button));
        }
        None
    }
}

fn navigation(code: u32) -> u32 {
    let Some(key) = Scancode::from_i32(code as i32) else {
        return GENERIC_UNASSIGNED;
    };
    match key {
        Scancode::Up => GENERIC_UP,
        Scancode::Down => GENERIC_DOWN,
        Scancode::Left => GENERIC_LEFT,
        Scancode::Right => GENERIC_RIGHT,
        Scancode::Return | Scancode::KpEnter => GENERIC_START,
        Scancode::Escape => GENERIC_CANCEL,
        Scancode::PageUp => GENERIC_MOREUP,
        Scancode::PageDown => GENERIC_MOREDOWN,
        Scancode::Pause => GENERIC_PAUSE,
        Scancode::Home => GENERIC_HOME,
        Scancode::End => GENERIC_END,
        _ => GENERIC_UNASSIGNED,
    }
}
