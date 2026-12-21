//! SDL joystick instances and PortMidi devices both feed the same router.
//! Preserve the instance ID across hotplug and keep the original event time.
#[cfg(any(test, performous_portmidi))]
use super::dispatch::report;
#[cfg(performous_portmidi)]
use super::ports::{MidiInput, PortMidi};
use super::{AXIS, GENERIC_UNASSIGNED, HAT, button_debug, ffi::*, joystick_axis};
#[cfg(any(test, performous_portmidi))]
use crate::logging::ffi::Level;
use crate::number::Decimal;
use crate::settings::Registry;
use std::fmt::Write;

impl Source {
    pub(crate) fn raw(self, hw: u32, value: f64, time: i64) -> InputEvent {
        InputEvent {
            source: self,
            device: DevType::GENERIC,
            hw,
            value,
            time,
            button: GENERIC_UNASSIGNED,
            nav: NavButton::NONE,
        }
    }

    pub fn describe(&self) -> Result<String, &'static str> {
        let mut text = String::new();
        self.write_description(&mut text)?;
        Ok(text)
    }

    fn write_description(&self, text: &mut String) -> Result<(), &'static str> {
        let Self {
            kind,
            device,
            channel,
        } = *self;
        match kind {
            SourceType::NONE => text.push_str("(None)"),
            SourceType::KEYBOARD => {
                write!(text, "(Keyboard {device}, instrument {channel})").unwrap()
            }
            SourceType::JOYSTICK => write!(text, "(Joystick {device})").unwrap(),
            SourceType::MIDI => write!(text, "(MIDI device {device}, channel {channel})").unwrap(),
            SourceType::N => {
                return Err("Unknown SOURCETYPE in controllers.cc SourceId operator<<");
            }
        }
        Ok(())
    }
}

fn joystick(instance: i32) -> Source {
    Source {
        kind: SourceType::JOYSTICK,
        device: instance as u32,
        channel: 0,
    }
}

pub fn joystick_button(instance: i32, index: u8, down: bool, time: i64) -> InputEvent {
    joystick(instance).raw(u32::from(index), f64::from(down), time)
}

pub fn joystick_motion(instance: i32, index: u8, raw: i16, time: i64) -> InputEvent {
    joystick(instance).raw(AXIS + u32::from(index), joystick_axis(raw), time)
}

pub fn joystick_hat(instance: i32, index: u8, value: u8, time: i64) -> InputEvent {
    joystick(instance).raw(HAT + u32::from(index), f64::from(value), time)
}

#[cfg(test)]
pub(super) fn named_device(bytes: &[u8]) -> DeviceName {
    DeviceName {
        present: true,
        bytes: bytes.to_vec(),
    }
}

impl DeviceName {
    // A non-null empty name is meaningful to the profile matcher.
    // Keep the original bytes for diagnostics as well as dispatch.
    pub(crate) fn label(self) -> Vec<u8> {
        if self.present {
            self.bytes
        } else {
            b"Unknown joystick".to_vec()
        }
    }
}

#[test]
fn controller_values_keep_the_desktop_exponents_and_nan_spelling() {
    let mut axis = joystick_motion(5, 2, 0, 13);
    axis.value = 1e-5;
    assert_eq!(
        axis.describe().unwrap(),
        "(Joystick 5) axis hw=2 value=1e-05"
    );
    let mut button = joystick_button(5, 2, true, 13);
    button.value = f64::NAN;
    assert_eq!(button.describe().unwrap(), "(Joystick 5) button hw=2 nan");
}

#[test]
fn joystick_labels_only_substitute_for_missing_instances() {
    assert_eq!(named_device(b"Gamepad\xff").label(), b"Gamepad\xff");
    assert_eq!(named_device(b"").label(), b"");
    assert_eq!(DeviceName::default().label(), b"Unknown joystick");
}

impl JoyEvent {
    pub fn input(&self, time: i64) -> Option<InputEvent> {
        Some(match self.kind {
            JoyKind::Press | JoyKind::Release => {
                joystick_button(self.instance, self.index, self.kind == JoyKind::Press, time)
            }
            JoyKind::Axis => joystick_motion(self.instance, self.index, self.value, time),
            JoyKind::Hat => joystick_hat(self.instance, self.index, self.value as u8, time),
            _ => return None,
        })
    }
}

#[cfg(any(test, performous_portmidi))]
struct MidiStream<S> {
    device: u32,
    stream: S,
}

#[cfg(performous_portmidi)]
pub(super) struct MidiSession {
    streams: Vec<MidiStream<MidiInput>>,
    library: PortMidi,
}

#[cfg(not(performous_portmidi))]
pub(super) enum MidiSession {}

#[cfg(not(performous_portmidi))]
impl MidiSession {
    pub(super) fn open(_: &Registry) -> Result<Option<Self>, String> {
        if cfg!(performous_desktop) {
            // With MIDI disabled, even a malformed port filter is ignored.
            Ok(None)
        } else {
            Err("recorded events must not open live controller ports".into())
        }
    }

    pub(super) fn label(&self, _: i32) -> Result<Vec<u8>, String> {
        match *self {}
    }

    pub(super) fn next(&mut self, _: i64) -> Option<InputEvent> {
        match *self {}
    }
}

#[cfg(any(test, performous_portmidi))]
trait PortList {
    type Stream;
    fn count(&self) -> i32;
    fn info(&self, id: i32) -> Result<PortInfo, String>;
    fn open(&mut self, id: i32) -> Result<Self::Stream, String>;
}

#[cfg(performous_portmidi)]
impl PortList for PortMidi {
    type Stream = MidiInput;
    fn count(&self) -> i32 {
        PortMidi::count(self)
    }
    fn info(&self, id: i32) -> Result<PortInfo, String> {
        Ok(PortMidi::info(self, id))
    }
    fn open(&mut self, id: i32) -> Result<Self::Stream, String> {
        // An input may have disappeared or changed since enumeration.
        if id < 0 || id >= self.count() {
            return Err("Invalid PortMidi device ID".into());
        }
        let info = self.info(id);
        info.check_input()?;
        self.open_input(id)
            .ok_or_else(|| info.error("Pm_OpenInput failed"))
    }
}

#[cfg(any(test, performous_portmidi))]
impl PortInfo {
    fn error(&self, message: &str) -> String {
        let name = if self.name.present {
            self.name.bytes.as_slice()
        } else {
            b"Unknown MIDI device"
        };
        format!("{}: {message}", String::from_utf8_lossy(name))
    }

    fn check_input(&self) -> Result<(), String> {
        if !self.valid {
            Err("Invalid PortMidi device ID".into())
        } else if !self.input {
            Err(self.error("The PortMidi device is an output device (input device needed)"))
        } else if self.opened {
            Err(self.error("The PortMidi device is already open"))
        } else {
            Ok(())
        }
    }

    pub(super) fn label(self, id: i32) -> Vec<u8> {
        if !self.name.present {
            return b"Unknown MIDI device".to_vec();
        }
        use std::io::Write;
        let mut label = Vec::with_capacity(13 + self.name.bytes.len());
        write!(label, "{id}: ").expect("writing to a vector");
        label.extend_from_slice(&self.name.bytes);
        label
    }
}

#[cfg(any(
    all(test, performous_bridge),
    all(performous_portmidi, performous_native_tables)
))]
fn native_order<S>(streams: &[MidiStream<S>]) -> Result<Vec<usize>, crate::HostError> {
    let ids: Vec<_> = streams.iter().map(|stream| stream.device).collect();
    crate::platform::tables::ffi::midi_order(&ids)
}

// If two ports post notes together, this is the order in which the
// controller sees them. Both libraries hash an unsigned device ID as itself.
#[cfg(any(test, performous_portmidi))]
fn order_ports<S>(streams: &mut [MidiStream<S>]) -> Result<(), crate::HostError> {
    use crate::platform::order;
    if streams.len() < 2 {
        return Ok(());
    }
    #[cfg(performous_native_tables)]
    let indices = native_order(streams)?;
    #[cfg(not(performous_native_tables))]
    let table = crate::platform::buckets::host();
    #[cfg(not(performous_native_tables))]
    let indices = table.arrange(
        0..streams.len(),
        |&i| table.port(streams[i].device),
        |&a, &b| streams[a].device == streams[b].device,
    );
    order::apply(streams, indices);
    Ok(())
}

#[cfg(performous_portmidi)]
impl MidiSession {
    pub(super) fn open(settings: &Registry) -> Result<Option<Self>, String> {
        let mut library = PortMidi::start()?;
        let input = settings.setting("game/midi_input");
        let input = input.get();
        let expression = std::str::from_utf8(input.text()?).map_err(|error| error.to_string())?;
        let mut streams = connect_midi(&mut library, expression)?;
        order_ports(&mut streams).map_err(|e| e.to_string())?;
        Ok(Some(Self { streams, library }))
    }

    pub(super) fn label(&self, id: i32) -> Result<Vec<u8>, String> {
        Ok(self.library.info(id).label(id))
    }

    pub(super) fn next(&mut self, time: i64) -> Option<InputEvent> {
        next_midi(time, |slot| {
            let port = self.streams.get_mut(slot)?;
            Some((port.device, port.stream.read()))
        })
    }
}

#[cfg(any(test, performous_portmidi))]
fn connect_midi<P: PortList>(
    ports: &mut P,
    expression: &str,
) -> Result<Vec<MidiStream<P::Stream>>, String> {
    let mut streams = Vec::new();
    let filter = super::pattern::Filter::expression(expression)?;
    let mut id = 0;
    while id < ports.count() {
        let mut open = || -> Result<(), String> {
            let info = ports.info(id)?;
            if !info.input || info.opened {
                return Ok(());
            }
            let name = info.label(id);
            if filter.matches(&name)? {
                streams.push(MidiStream {
                    device: id as u32,
                    stream: ports.open(id)?,
                });
                let mut message = Vec::from(b"MIDI device ");
                message.extend_from_slice(&name);
                message.extend_from_slice(b" opened.");
                report(Level::Info, message);
            }
            Ok(())
        };
        if let Err(e) = open() {
            report(Level::Warning, format!("MIDI device error: {e}."));
        }
        id += 1;
    }
    Ok(streams)
}

/// A note restarts the scan at the first port. Other messages and empty
/// reads advance to the next port, leaving later messages for another pass.
#[cfg(any(test, performous_portmidi))]
fn next_midi(
    time: i64,
    mut read: impl FnMut(usize) -> Option<(u32, MidiRead)>,
) -> Option<InputEvent> {
    let mut slot = 0;
    loop {
        let (device, event) = read(slot)?;
        slot += 1;
        if event.count != 1 {
            continue;
        }
        let note = super::midi_note(event.message);
        if note.channel != 0 {
            report(
                Level::Info,
                format!(
                    "MIDI note ON/OFF event: ch={}, note={}, vel={}",
                    note.channel, note.note, note.velocity
                ),
            );
            return Some(note.event(device, time));
        }
    }
}

impl MidiNote {
    pub fn event(&self, device: u32, time: i64) -> InputEvent {
        Source {
            kind: SourceType::MIDI,
            device,
            channel: self.channel,
        }
        .raw(self.note, self.value, time)
    }
}

impl InputEvent {
    pub fn describe(&self) -> Result<String, &'static str> {
        self.message("", "")
    }

    // Write directly into the string handed to the log queue. Keep the
    // raw device prefix and mapped hardware value in their original order.
    pub(super) fn message(&self, prefix: &str, suffix: &str) -> Result<String, &'static str> {
        let mut text = String::with_capacity(prefix.len() + 96 + suffix.len());
        text.push_str(prefix);
        self.source.write_description(&mut text)?;
        let Self {
            button,
            device,
            hw,
            value,
            ..
        } = *self;
        if button != GENERIC_UNASSIGNED {
            let label = button_debug(device, button);
            if label.is_empty() {
                return Err("Invalid Button value in controllers.cc buttonDebug");
            }
            // Mapped events historically print the hardware ID as the value.
            write!(text, " {label} value={hw}").unwrap();
        } else if (AXIS..=AXIS + 0xffff).contains(&hw) {
            write!(text, " axis hw={} value={}", hw - AXIS, Decimal(value)).unwrap();
        } else if (HAT..=HAT + 0xffff).contains(&hw) {
            write!(text, " hat hw={} ", hw - HAT).unwrap();
            let mask = value as u32;
            if mask & 15 == 0 {
                text.push_str("centered");
            }
            for (bit, direction) in [(1, "up"), (4, "down"), (8, "left"), (2, "right")] {
                if mask & bit != 0 {
                    text.push_str(direction);
                }
            }
        } else {
            write!(text, " button hw={hw} {}", Decimal(value)).unwrap();
        }
        text.push_str(suffix);
        Ok(text)
    }
}

#[cfg(test)]
mod midi_poll {
    use super::*;
    use std::collections::VecDeque;

    #[test]
    fn failed_and_empty_reads_skip_the_port_even_with_note_bytes() {
        for count in [-1, 0, 2] {
            let note = next_midi(37, |slot| match slot {
                0 => Some((
                    3,
                    MidiRead {
                        count,
                        message: 0x7f_24_99,
                    },
                )),
                1 => Some((
                    4,
                    MidiRead {
                        count: 1,
                        message: 0x7f_25_99,
                    },
                )),
                _ => None,
            })
            .unwrap();
            assert_eq!((note.source.device, note.hw, note.time), (4, 37, 37));
        }
    }

    #[test]
    fn one_read_per_port_until_a_note_then_restart_at_first_port() {
        let mut a = VecDeque::from([0x40_24_a0, 0x7f_24_99, 0x20_24_89, 0x10_24_b0, 0x5a_24_99]);
        let mut b = VecDeque::from([0x12_25_91, 0x55_25_a1]);
        let mut reads = Vec::new();
        let event = |value: Option<u32>| MidiRead {
            count: i32::from(value.is_some()),
            message: value.unwrap_or_default(),
        };
        let mut read = |slot| match slot {
            0 => {
                reads.push(8);
                Some((8, event(a.pop_front())))
            }
            1 => {
                reads.push(4);
                Some((4, event(b.pop_front())))
            }
            _ => None,
        };
        let first = next_midi(1234, &mut read).unwrap();
        assert_eq!(
            (
                first.source.device,
                first.source.channel,
                first.hw,
                first.time
            ),
            (4, 2, 37, 1234)
        );
        let press = next_midi(1234, &mut read).unwrap();
        assert_eq!(
            (
                press.source.device,
                press.source.channel,
                press.hw,
                press.time
            ),
            (8, 10, 36, 1234)
        );
        assert_eq!(press.value, 1.);
        assert_eq!(next_midi(1234, &mut read).unwrap().value, 0.);
        assert!(next_midi(1234, &mut read).is_none());
        assert_eq!(next_midi(2000, &mut read).unwrap().time, 2000);
        assert!(next_midi(2000, &mut read).is_none());
        assert_eq!(reads, [8, 4, 8, 8, 8, 4, 8, 8, 4]);
    }
}

#[cfg(test)]
mod midi_selection {
    use super::*;

    #[test]
    #[cfg(performous_bridge)]
    fn port_priority_matches_native_polling_for_gaps_and_collisions() {
        for step in [1, 2, 7, 13, 26, 31] {
            for len in (2..=16).chain([
                23, 24, 29, 30, 47, 48, 59, 60, 97, 98, 127, 128, 258, 542, 1110, 2358, 5088,
                10273, 10274, 12853, 12854, 25718, 51438,
            ]) {
                let mut ports: Vec<_> = (0..len)
                    .map(|i| MidiStream {
                        device: i * step + i / 3,
                        stream: (),
                    })
                    .collect();
                let order = native_order(&ports).unwrap();
                let expected: Vec<_> = order.iter().map(|&i| ports[i].device).collect();
                order_ports(&mut ports).unwrap();
                assert!(ports.iter().map(|p| p.device).eq(expected));
            }
        }
    }

    #[derive(Default)]
    struct Ports(Vec<i32>);

    impl PortList for Ports {
        type Stream = i32;
        fn count(&self) -> i32 {
            6
        }
        fn info(&self, id: i32) -> Result<PortInfo, String> {
            Ok(PortInfo {
                valid: true,
                input: id != 0,
                opened: id == 1,
                name: named_device(if id == 4 { b"Other" } else { b"Pad" }),
            })
        }
        fn open(&mut self, id: i32) -> Result<Self::Stream, String> {
            self.0.push(id);
            if id == 3 {
                Err("unavailable".into())
            } else {
                Ok(id)
            }
        }
    }

    #[test]
    fn driver_names_copy_null_empty_and_non_utf8_labels() {
        use abistr::CStrPtr;
        let copied = |name: CStrPtr<'_>| DeviceName::from(name);
        assert_eq!(copied(CStrPtr::NULL).label(), b"Unknown joystick");
        assert_eq!(copied(c"".into()).label(), b"");
        let raw = CStrPtr::from_units_with_nul(b"Pad\xff\0").unwrap();
        assert_eq!(copied(raw).label(), b"Pad\xff");
    }

    #[test]
    fn port_labels_keep_raw_bytes_and_distinguish_missing_and_empty_names() {
        let named = |bytes: &[u8]| PortInfo {
            name: named_device(bytes),
            ..PortInfo::default()
        };
        assert_eq!(named(b"Pad\xff").label(12), b"12: Pad\xff");
        assert_eq!(named(b"").label(0), b"0: ");
        assert_eq!(PortInfo::default().label(1), b"Unknown MIDI device");
    }

    #[test]
    fn rechecks_port_status_immediately_before_opening() {
        let mut info = PortInfo::default();
        assert_eq!(
            info.check_input().unwrap_err(),
            "Invalid PortMidi device ID"
        );
        info.valid = true;
        assert_eq!(
            info.check_input().unwrap_err(),
            "Unknown MIDI device: The PortMidi device is an output device (input device needed)"
        );
        info.input = true;
        info.opened = true;
        info.name = named_device(b"Keys");
        assert_eq!(
            info.check_input().unwrap_err(),
            "Keys: The PortMidi device is already open"
        );
        info.opened = false;
        assert!(info.check_input().is_ok());
    }

    #[test]
    fn only_unopened_inputs_matching_the_midi_setting_are_tried() {
        let mut ports = Ports::default();
        let streams = connect_midi(&mut ports, "").unwrap();
        assert_eq!(
            streams
                .iter()
                .map(|p| (p.device, p.stream))
                .collect::<Vec<_>>(),
            [(2, 2), (4, 4), (5, 5)]
        );
        assert_eq!(ports.0, [2, 3, 4, 5]);
        ports.0.clear();
        connect_midi(&mut ports, "Pad").unwrap();
        assert_eq!(ports.0, [2, 3, 5]);
        ports.0.clear();
        connect_midi(&mut ports, "^[34]:").unwrap();
        assert_eq!(ports.0, [3, 4]);
        ports.0.clear();
        assert!(connect_midi(&mut ports, "[").is_err());
        assert!(ports.0.is_empty());
    }
}

impl Claim {
    /// Queue the same neutral input as a freshly opened instrument.
    pub fn wake(&mut self) {
        let source = Source {
            kind: SourceType::NONE,
            device: 0,
            channel: 0,
        };
        self.events.push(source.raw(0, 0., 0));
    }
}

#[cfg(all(test, not(performous_desktop)))]
#[test]
fn recorded_input_does_not_initialize_live_midi() {
    let error = MidiSession::open(&Registry::default()).err().unwrap();
    assert_eq!(error, "recorded events must not open live controller ports");
}
