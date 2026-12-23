use super::*;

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
                match code {
                    UP => GENERIC_VOLUME_UP,
                    DOWN => GENERIC_VOLUME_DOWN,
                    P => GENERIC_PAUSE,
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

// SDL2 scancodes are USB keyboard usage IDs, independent of the keyboard layout.
const P: u32 = 19;
const ENTER: u32 = 40;
const RIGHT: u32 = 79;
const LEFT: u32 = 80;
const DOWN: u32 = 81;
const UP: u32 = 82;
const KP_ENTER: u32 = 88;

impl Modes {
    fn instrument(self, code: u32) -> Option<(DevType, u32)> {
        if !self.enabled {
            return None;
        }
        if self.guitar {
            let button = match code {
                42 => GUITAR_WHAMMY,       // Backspace
                49 | 56 => GUITAR_GODMODE, // Backslash or slash
                229 => GUITAR_PICK_UP,     // Right shift
                ENTER | KP_ENTER => GUITAR_PICK_DOWN,
                58 | 30 | 29 => GUITAR_GREEN, // F1, 1, Z
                59 | 31 | 27 => GUITAR_RED,   // F2, 2, X
                60 | 32 | 6 => GUITAR_YELLOW, // F3, 3, C
                61 | 33 | 25 => GUITAR_BLUE,  // F4, 4, V
                62 | 34 | 5 => GUITAR_ORANGE, // F5, 5, B
                _ => GENERIC_UNASSIGNED,
            };
            if button != GENERIC_UNASSIGNED {
                return Some((DevType::Guitar, button));
            }
        }
        if self.keytar && (64..=69).contains(&code) {
            // F7..F12
            return Some((DevType::Keytar, code - 64));
        }
        if self.drumkit {
            let button = match code {
                37 => DRUMS_YELLOW_CYMBAL, // 8
                38 => DRUMS_BLUE_CYMBAL,   // 9
                39 => DRUMS_GREEN_CYMBAL,  // 0
                24 => DRUMS_RED,           // U
                12 => DRUMS_YELLOW_TOM,    // I
                18 => DRUMS_BLUE_TOM,      // O
                P => DRUMS_GREEN_TOM,
                44 => DRUMS_KICK, // Space
                _ => GENERIC_UNASSIGNED,
            };
            if button != GENERIC_UNASSIGNED {
                return Some((DevType::Drums, button));
            }
        }
        if self.dancepad {
            let button = match code {
                LEFT | 92 => DANCEPAD_LEFT,
                DOWN | 90 | 93 => DANCEPAD_DOWN,
                UP | 96 => DANCEPAD_UP,
                RIGHT | 94 => DANCEPAD_RIGHT,
                89 => DANCEPAD_DOWN_LEFT,
                91 => DANCEPAD_DOWN_RIGHT,
                95 => DANCEPAD_UP_LEFT,
                97 => DANCEPAD_UP_RIGHT,
                _ => return None,
            };
            return Some((DevType::DancePad, button));
        }
        None
    }
}

fn navigation(code: u32) -> u32 {
    match code {
        UP => GENERIC_UP,
        DOWN => GENERIC_DOWN,
        LEFT => GENERIC_LEFT,
        RIGHT => GENERIC_RIGHT,
        ENTER | KP_ENTER => GENERIC_START,
        41 => GENERIC_CANCEL,
        75 => GENERIC_MOREUP,
        78 => GENERIC_MOREDOWN,
        72 => GENERIC_PAUSE,
        74 => GENERIC_HOME,
        77 => GENERIC_END,
        _ => GENERIC_UNASSIGNED,
    }
}
