//! The low byte selects a button, the next bits select the instrument
//! plane. Generic actions from 0x10000 upwards work on every device.
use super::types::{DevType, NavButton};

// Each row supplies the public ID, XML spelling, menu action and log
// label. Match the device before generic names so e.g. dance directions
// stay playable notes even when they share names with navigation keys.
macro_rules! buttons {
    // These names also appear in controller diagnostics.
    (@nav CANCEL) => { NavButton::Cancel };
    (@nav DOWN) => { NavButton::Down };
    (@nav END) => { NavButton::End };
    (@nav HOME) => { NavButton::Home };
    (@nav LEFT) => { NavButton::Left };
    (@nav MOREDOWN) => { NavButton::MoreDown };
    (@nav MOREUP) => { NavButton::MoreUp };
    (@nav NONE) => { NavButton::None };
    (@nav PAUSE) => { NavButton::Pause };
    (@nav RIGHT) => { NavButton::Right };
    (@nav SOME) => { NavButton::Instrument };
    (@nav START) => { NavButton::Start };
    (@nav UP) => { NavButton::Up };
    (@nav VOLUME_DOWN) => { NavButton::VolumeDown };
    (@nav VOLUME_UP) => { NavButton::VolumeUp };
    (@device Generic) => { _ };
    (@device $kind:ident) => { DevType::$kind };
    ($lookup:ident, $binding:ident; $(
        $kind:ident $label:literal { $(
            $(#[$attr:meta])* $vis:vis const $id:ident = $value:literal, $name:ident => $nav:ident;
        )+ }
    )+) => {
        $($( $(#[$attr])* $vis const $id: u32 = $value; )+)+

        pub(super) fn $lookup(device: DevType, name: &str) -> Option<u32> {
            match (device, name) {
                $($( (DevType::$kind, stringify!($name)) => Some($id), )+)+
                _ => None,
            }
        }

        pub(super) fn $binding(device: DevType, id: u32) -> (NavButton, &'static str) {
            match (device, id) {
                $($( (buttons!(@device $kind), $id) => (
                    buttons!(@nav $nav),
                    concat!($label, " ", stringify!($name), " (NavButton::", stringify!($nav), ")"),
                ), )+)+
                _ => (NavButton::None, ""),
            }
        }
    };
}

buttons! {
    button_id, binding;
    Guitar "GUITAR" {
        pub const GUITAR_GREEN = 0, GREEN => SOME;
        pub const GUITAR_RED = 1, RED => SOME;
        pub const GUITAR_YELLOW = 2, YELLOW => SOME;
        pub const GUITAR_BLUE = 3, BLUE => SOME;
        pub const GUITAR_ORANGE = 4, ORANGE => SOME;
        pub const GUITAR_PICK_DOWN = 11, PICK_DOWN => DOWN;
        pub const GUITAR_PICK_UP = 10, PICK_UP => UP;
        pub const GUITAR_GODMODE = 0xF00, GODMODE => NONE;
        pub const GUITAR_WHAMMY = 0xF01, WHAMMY => NONE;
    }
    Drums "DRUMS" {
        pub const DRUMS_KICK = 0x000, KICK => START;
        pub const DRUMS_RED = 0x001, RED => LEFT;  // Snare
        pub const DRUMS_YELLOW = 0x002, YELLOW => UP;
        pub const DRUMS_BLUE = 0x003, BLUE => DOWN;
        pub const DRUMS_GREEN = 0x004, GREEN => RIGHT;
        pub const DRUMS_YELLOW_TOM = 0x102, YELLOW_TOM => UP;  // Tom 1
        pub const DRUMS_BLUE_TOM = 0x103, BLUE_TOM => DOWN;  // Tom 2
        pub const DRUMS_GREEN_TOM = 0x104, GREEN_TOM => RIGHT;  // Tom 3
        pub const DRUMS_YELLOW_CYMBAL = 0x202, YELLOW_CYMBAL => SOME;  // Hi-Hat
        pub const DRUMS_BLUE_CYMBAL = 0x203, BLUE_CYMBAL => SOME;  // Ride
        pub const DRUMS_GREEN_CYMBAL = 0x204, GREEN_CYMBAL => SOME;  // Crash
    }
    Keytar "KEYTAR" {
        pub const KEYTAR_C = 0, C => SOME;
        pub const KEYTAR_D = 1, D => SOME;
        pub const KEYTAR_E = 2, E => SOME;
        pub const KEYTAR_F = 3, F => SOME;
        pub const KEYTAR_G = 4, G => SOME;
        pub const KEYTAR_GODMODE = 5, GODMODE => NONE;
        pub const KEYTAR_WHAMMY = 6, WHAMMY => NONE;
    }
    DancePad "DANCEPAD" {
        pub const DANCEPAD_LEFT = 0, LEFT => LEFT;
        pub const DANCEPAD_DOWN = 1, DOWN => DOWN;
        pub const DANCEPAD_UP = 2, UP => UP;
        pub const DANCEPAD_RIGHT = 3, RIGHT => RIGHT;
        pub const DANCEPAD_DOWN_LEFT = 4, DOWN_LEFT => SOME;
        pub const DANCEPAD_DOWN_RIGHT = 5, DOWN_RIGHT => MOREUP;
        pub const DANCEPAD_UP_LEFT = 6, UP_LEFT => MOREDOWN;
        pub const DANCEPAD_UP_RIGHT = 7, UP_RIGHT => SOME;
    }
    Generic "GENERIC" {
        pub const GENERIC_UNASSIGNED = 0x10000, UNASSIGNED => NONE;
        pub const GENERIC_START = 0x10001, START => START;
        pub const GENERIC_CANCEL = 0x10002, CANCEL => CANCEL;
        pub const GENERIC_UP = 0x10010, UP => UP;
        pub const GENERIC_DOWN = 0x10011, DOWN => DOWN;
        pub const GENERIC_LEFT = 0x10012, LEFT => LEFT;
        pub const GENERIC_RIGHT = 0x10013, RIGHT => RIGHT;
        pub const GENERIC_MOREUP = 0x10020, MOREUP => MOREUP;
        pub const GENERIC_MOREDOWN = 0x10021, MOREDOWN => MOREDOWN;
        pub const GENERIC_VOLUME_UP = 0x10022, VOLUME_UP => VOLUME_UP;
        pub const GENERIC_VOLUME_DOWN = 0x10023, VOLUME_DOWN => VOLUME_DOWN;
        pub const GENERIC_PAUSE = 0x10024, PAUSE => PAUSE;
        pub const GENERIC_HOME = 0x10025, HOME => HOME;
        pub const GENERIC_END = 0x10026, END => END;
    }
}

#[test]
fn shared_names_prefer_instrument_buttons_and_generic_ids_work_on_every_device() {
    assert_eq!(button_id(DevType::Generic, "LEFT"), Some(GENERIC_LEFT));
    assert_eq!(button_id(DevType::DancePad, "LEFT"), Some(DANCEPAD_LEFT));
    assert_eq!(
        binding(DevType::Guitar, GENERIC_LEFT),
        (NavButton::Left, "GENERIC LEFT (NavButton::LEFT)")
    );
    assert_eq!(
        binding(DevType::Drums, DRUMS_GREEN_CYMBAL),
        (
            NavButton::Instrument,
            "DRUMS GREEN_CYMBAL (NavButton::SOME)"
        )
    );
    assert_eq!(
        binding(DevType::Piano, DRUMS_GREEN_CYMBAL),
        (NavButton::None, "")
    );
}
