//! Controller translation, gameplay input and menu navigation.
//! Hardware timestamps are integer steady-clock nanoseconds.
mod assignments;
mod pattern;
pub use assignments::{Bindings, bindings};
mod devices;
mod dispatch;
pub use devices::{EventQueue, queue};
pub(crate) use dispatch::idle_controllers;
pub(crate) use dispatch::{ControllerState, controllers};
mod hardware;
pub use hardware::{joystick_button, joystick_hat, joystick_motion};
mod keyboard;
pub use keyboard::{Key, Keyboard, keyboard};
mod profiles;
pub use profiles::parse_profiles;

use std::collections::{BTreeMap, VecDeque};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "input")]
mod native {
    #[repr(i32)]
    #[derive(Debug, PartialEq, Eq, Hash)]
    enum SourceType {
        NONE,
        JOYSTICK,
        MIDI,
        KEYBOARD,
        N,
    }
    #[repr(u32)]
    #[derive(Debug, PartialEq, Eq)]
    enum DevType {
        GENERIC,
        VOCALS,
        GUITAR,
        DRUMS,
        KEYTAR,
        PIANO,
        DANCEPAD,
        N,
    }
    #[repr(i32)]
    #[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum NavButton {
        NONE,
        SOME,
        START,
        CANCEL,
        PAUSE,
        REPEAT = 0x80,
        UP,
        DOWN,
        LEFT,
        RIGHT,
        MOREUP,
        MOREDOWN,
        VOLUME_UP,
        VOLUME_DOWN,
        HOME,
        END,
    }
    #[repr(i32)]
    #[derive(Debug, PartialEq, Eq)]
    enum NavMenu {
        NONE,
        A_PREV,
        A_NEXT,
        B_PREV,
        B_NEXT,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
    struct Source {
        kind: SourceType,
        device: u32,
        channel: u32,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum JoyKind {
        Other,
        Press,
        Release,
        Axis,
        Hat,
    }
    #[derive(Debug, Copy, Clone)]
    struct JoyEvent {
        kind: JoyKind,
        instance: i32,
        index: u8,
        value: i16,
    }
    struct Claim {
        source: Source,
        device: DevType,
        events: Box<EventQueue>,
    }
    #[derive(Debug, Copy, Clone)]
    struct Action {
        source: Source,
        device: DevType,
        button: NavButton,
        menu: NavMenu,
        time: i64,
        repeat: u32,
    }
    #[derive(Default)]
    struct JoystickName {
        present: bool,
        bytes: Vec<u8>,
    }
    #[derive(Default)]
    struct PortInfo {
        valid: bool,
        named: bool,
        input: bool,
        opened: bool,
        name: Vec<u8>,
    }
    struct MidiStream {
        device: u32,
        stream: UniquePtr<MidiInput>,
    }
    // SAFETY: Rust owns each handle and only calls it on the SDL thread.
    // The host returns owned values and never retains a Rust reference.
    unsafe extern "C++" {
        include!("controllerhost.hh");
        type ControllerHost;
        fn joystick_name(self: &ControllerHost, instance: i32) -> Result<JoystickName>;
        fn start_midi(self: Pin<&mut ControllerHost>) -> bool;
        fn count(self: &ControllerHost) -> i32;
        fn info(self: &ControllerHost, id: i32) -> Result<PortInfo>;
        fn open(
            self: Pin<&mut ControllerHost>,
            id: i32,
            capacity: i32,
        ) -> Result<UniquePtr<MidiInput>>;
        fn midi_order(ports: &[MidiStream]) -> Result<Vec<usize>>;
        type MidiInput;
        fn read(self: Pin<&mut MidiInput>) -> u32;
        type NativePattern;
        fn compile_pattern(expression: &str) -> Result<UniquePtr<NativePattern>>;
        fn matches(self: &NativePattern, name: &[u8]) -> Result<bool>;
    }
    extern "C++" {
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        include!("encodinghost.hh");
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
    }
    extern "Rust" {
        #[derive(ExternType)]
        type ControllerState;
        fn controllers(
            codecs: &Codecs,
            settings: &Registry,
            ports: UniquePtr<ControllerHost>,
        ) -> Result<Box<ControllerState>>;
        #[derive(ExternType)]
        type Router;
        fn router(self: &mut ControllerState) -> &mut Router;
        fn idle_controllers() -> Box<ControllerState>;
        fn enable_devices(self: &mut Router, enabled: bool);
        #[cxx_name = "empty_router"]
        fn router() -> Box<Router>;

        type EventQueue;
        fn queue() -> Box<EventQueue>;
    }
}

/// The platform supplies raw device data. Mapping and input batches stay
/// with the Rust router until a screen consumes the resulting action.
pub mod ffi {
    pub use super::native::*;
    #[derive(Debug, Copy, Clone, Default)]
    pub struct Modes {
        pub enabled: bool,
        pub guitar: bool,
        pub keytar: bool,
        pub drumkit: bool,
        pub dancepad: bool,
    }
    #[derive(Debug, Copy, Clone)]
    pub struct KeyPress {
        pub scancode: u32,
        pub down: bool,
        pub modifiers: u16,
        pub shortcut: u16,
        pub time: i64,
    }
    pub struct KeyResult {
        pub event: InputEvent,
        pub message: String,
        pub changed: bool,
    }
    #[derive(Debug, Default)]
    pub struct MidiNote {
        pub channel: u32,
        pub note: u32,
        pub velocity: u32,
        pub value: f64,
    }

    #[derive(Debug)]
    pub struct Mapping {
        pub hw: u32,
        pub buttons: [u32; 7],
    }
    #[derive(Debug)]
    pub struct Profile {
        pub name: String,
        pub description: String,
        pub source: SourceType,
        pub device: DevType,
        pub has_regex: bool,
        pub pattern: String,
        pub device_min: u32,
        pub device_max: u32,
        pub channel_min: u32,
        pub channel_max: u32,
        pub latency: f64,
        pub mappings: Vec<Mapping>,
    }
    #[derive(Default)]
    pub struct Profiles {
        pub definitions: Vec<Profile>,
        pub warnings: Vec<String>,
    }
    #[derive(Debug, Copy, Clone)]
    pub struct InputEvent {
        pub source: Source,
        pub device: DevType,
        pub hw: u32,
        pub button: u32,
        pub nav: NavButton,
        pub value: f64,
        pub time: i64,
    }
    pub struct Definition {
        pub index: usize,
        pub native: bool,
        pub replaced: bool,
    }
    pub struct Assignment {
        pub found: bool,
        pub name: String,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum SourceState {
        Unknown,
        Missing,
        Assigned,
    }
    pub struct Batch {
        pub state: SourceState,
        pub events: [InputEvent; 7],
        pub count: usize,
        pub mapped: bool,
    }
}

use ffi::*;
mod buttons;
pub use buttons::*;

pub const AXIS: u32 = 0x1000_0000;
pub const HAT: u32 = 0x1100_0000;

pub fn button_debug(device: DevType, id: u32) -> &'static str {
    binding(device, id).1
}

pub fn joystick_axis(raw: i16) -> f64 {
    let v = (f64::from(raw) + 0.5) / 32767.5;
    if v.abs() <= 0.001 { 0.0 } else { v }
}

/// MIDI Note Off has the same effect as a Note On with zero velocity.
/// Channel zero indicates that this message is unrelated to note input.
pub fn midi_note(message: u32) -> MidiNote {
    let velocity = match message & 0xf0 {
        0x80 => 0,
        0x90 => (message >> 16) & 0xff,
        _ => return MidiNote::default(),
    };
    MidiNote {
        channel: (message & 15) + 1,
        note: (message >> 8) & 0xff,
        velocity,
        value: f64::from(velocity) / 127.0,
    }
}

fn menu(device: DevType, nav: NavButton) -> NavMenu {
    use NavButton as N;
    match (device == DevType::GUITAR, nav) {
        (true, N::UP) | (false, N::LEFT) => NavMenu::A_PREV,
        (true, N::DOWN) | (false, N::RIGHT) => NavMenu::A_NEXT,
        (false, N::UP) | (true, N::LEFT) => NavMenu::B_PREV,
        (false, N::DOWN) | (true, N::RIGHT) => NavMenu::B_NEXT,
        _ => NavMenu::NONE,
    }
}

#[derive(Default)]
pub struct Router {
    keyboard: Keyboard,
    devices: devices::Devices,
    values: BTreeMap<(u32, u32), f64>,
    actions: VecDeque<Action>,
    // All devices share one repeat timer per navigation direction.
    held: BTreeMap<NavButton, Action>,
    previous: i64,
}

pub fn router() -> Box<Router> {
    Box::default()
}

impl Batch {
    fn empty(event: InputEvent, state: SourceState) -> Self {
        Self {
            state,
            events: [event; 7],
            count: 0,
            mapped: false,
        }
    }
}

impl Router {
    pub fn route(&mut self, mut event: InputEvent, profile: &Profile) -> Batch {
        event.device = profile.device;
        event.time = event.time.saturating_sub((profile.latency * 1e9) as i64);
        let mut batch = Batch::empty(event, SourceState::Assigned);
        let Ok(index) = profile.mappings.binary_search_by_key(&event.hw, |m| m.hw) else {
            return batch;
        };
        batch.mapped = true;
        let v = event.value;
        let mut values = [
            v,
            v.clamp(0.0, 1.0),
            (-v).clamp(0.0, 1.0),
            0.0,
            0.0,
            0.0,
            0.0,
        ];
        let count = if (HAT..=HAT + 0xffff).contains(&event.hw) {
            for (slot, mask) in values[3..].iter_mut().zip([1, 4, 8, 2]) {
                *slot = f64::from((v as u32 & mask) != 0);
            }
            7
        } else {
            3
        };
        for (&button, value) in profile.mappings[index].buttons[..count].iter().zip(values) {
            event.button = button;
            event.value = value;
            if self.direct(&mut event) {
                batch.events[batch.count] = event;
                batch.count += 1;
            }
        }
        batch
    }

    pub fn direct(&mut self, event: &mut InputEvent) -> bool {
        if event.button == GENERIC_UNASSIGNED {
            return false;
        }
        let value = self
            .values
            .entry((event.source.key(), event.button))
            .or_insert(f64::NAN);
        if *value == event.value {
            return false;
        }
        *value = event.value;
        event.nav = binding(event.device, event.button).0;
        self.dispatch(*event);
        if event.nav == NavButton::NONE {
            return true;
        }
        if event.value != 0.0 {
            let action = Action {
                source: event.source,
                device: event.device,
                button: event.nav,
                menu: menu(event.device, event.nav),
                time: event.time,
                repeat: 0,
            };
            self.actions.push_back(action);
            if event.nav >= NavButton::REPEAT {
                self.held.entry(event.nav).or_insert(action);
            }
        } else {
            self.held.remove(&event.nav);
        }
        true
    }

    pub fn process(&mut self, now: i64) {
        let spike = now.saturating_sub(self.previous) > 50_000_000;
        self.previous = now;
        for action in self.held.values_mut() {
            if spike {
                action.time = now;
                continue;
            }
            let delay = 2.0 / (10.0 + f64::from(action.repeat));
            let elapsed = now.saturating_sub(action.time) as f64 / 1e9;
            if elapsed >= delay {
                // At most one repeat per direction per frame. Keep the fractional
                // frame remainder by advancing from the scheduled time.
                action.repeat = action.repeat.saturating_add(1);
                action.time = action.time.saturating_add((delay * 1e9) as i64);
                self.actions.push_back(*action);
            }
        }
    }

    pub fn pop_action(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }

    pub fn next_action(&mut self, action: &mut Action) -> bool {
        let Some(next) = self.pop_action() else {
            return false;
        };
        *action = next;
        true
    }
}

#[test]
fn axis_dead_zone_matches_the_original_tolerance_for_every_raw_value() {
    for raw in i16::MIN..=i16::MAX {
        let v = (f64::from(raw) + 0.5) / 32767.5;
        let expected = if crate::number::nearly_equal(v, 0., 0.001) {
            0.
        } else {
            v
        };
        assert_eq!(joystick_axis(raw).to_bits(), expected.to_bits());
    }
}
