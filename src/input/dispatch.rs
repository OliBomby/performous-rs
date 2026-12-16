//! Keep button delivery and the diagnostic for that delivery together.
//! The platform only looks up the device name on first contact.
use super::ffi::{self, JoyEvent, MidiHost, SourceType};
use super::hardware::MidiStream;
use super::{Bindings, GENERIC_UNASSIGNED, InputEvent, KeyPress, Modes, Router, SourceState};
use crate::encoding::ffi::Codecs;
use crate::logging::{
    ffi::{Level, System},
    record,
};
use cxx::UniquePtr;

pub(super) fn report(level: Level, message: impl AsRef<[u8]>) {
    record(System::CONTROLLERS, level, message.as_ref());
}

fn processed(event: &InputEvent) -> Result<(), &'static str> {
    report(
        Level::Info,
        format!("Processing controller event {}.", event.describe()?),
    );
    Ok(())
}

pub struct ControllerState {
    // Fields drop in declaration order. Close the streams before PortMidi
    // terminates and release joystick references last.
    streams: Vec<MidiStream>,
    midi: UniquePtr<MidiHost>,
    router: Router,
    bindings: Bindings,
    #[cfg(feature = "desktop-sdl")]
    joysticks: Vec<sdl2::joystick::Joystick>,
}

impl Default for ControllerState {
    fn default() -> Self {
        Self {
            midi: UniquePtr::null(),
            streams: Vec::new(),
            router: Router::default(),
            bindings: Bindings::default(),
            #[cfg(feature = "desktop-sdl")]
            joysticks: Vec::new(),
        }
    }
}

#[cfg(feature = "native-tests")]
pub(crate) fn idle_controllers() -> Box<ControllerState> {
    Box::default()
}

pub(crate) fn controllers(
    codecs: &Codecs,
    settings: &crate::settings::Registry,
) -> Result<ControllerState, String> {
    let paths = crate::assets::locations();
    let mut state = ControllerState::default();
    for (root, name) in [
        (&paths.share, "config/controllers.xml"),
        (&paths.config, "controllers.xml"),
    ] {
        let path = crate::library::native_path(&root.bytes)
            .map_err(|e| e.to_string())?
            .join(name);
        if let Some(profiles) =
            codecs.load_layer(&path, System::CONTROLLERS, super::parse_profiles)?
        {
            state.bindings.install(profiles)?;
        }
    }
    #[cfg(feature = "desktop-sdl")]
    {
        state.joysticks = crate::sdl::open_joysticks()?;
    }
    state.midi = ffi::start_midi().map_err(|error| error.to_string())?;
    if let Some(host) = state.midi.as_mut() {
        state.streams = super::hardware::open_midi(host, settings)?;
    }
    Ok(state)
}

impl ControllerState {
    pub fn router(&mut self) -> &mut Router {
        &mut self.router
    }

    fn hardware(&mut self, input: InputEvent) -> Result<(), String> {
        if !self.router.dispatch_device(input, &self.bindings)? {
            let id = input.source.device as i32;
            let name = if input.source.kind == SourceType::MIDI {
                self.midi
                    .as_ref()
                    .ok_or("Missing MIDI host")?
                    .info(id)
                    .map_err(|e| e.to_string())?
                    .label(id)
            } else {
                ffi::joystick_name(id).map_err(|e| e.to_string())?.label()
            };
            self.router
                .identify_device(input, &mut self.bindings, &name)?;
        }
        Ok(())
    }

    pub fn joystick(&mut self, event: JoyEvent, now: i64) -> Result<bool, String> {
        let Some(input) = event.input(now) else {
            return Ok(false);
        };
        self.hardware(input)?;
        Ok(true)
    }

    pub(crate) fn poll(&mut self, now: i64) -> Result<(), String> {
        while let Some(input) = super::hardware::next_midi(now, |slot| {
            let port = self.streams.get_mut(slot)?;
            Some((port.device, port.stream.pin_mut().read()))
        }) {
            self.hardware(input)?;
        }
        self.router.process(now);
        Ok(())
    }
}

impl Router {
    pub fn dispatch_key(&mut self, press: KeyPress, modes: Modes) -> Result<bool, &'static str> {
        let key = self.key_event(press, modes);
        if !key.message.is_empty() {
            report(
                Level::Info,
                format!("Keyboard mode change: {}.", key.message),
            );
        }
        if key.changed {
            processed(&key.event)?;
        }
        Ok(key.event.button != GENERIC_UNASSIGNED)
    }

    pub fn dispatch_device(
        &mut self,
        input: InputEvent,
        bindings: &Bindings,
    ) -> Result<bool, &'static str> {
        let batch = self.route_device(input, bindings);
        match batch.state {
            SourceState::Unknown => return Ok(false),
            SourceState::Missing => return Ok(true),
            _ => {}
        }
        for event in &batch.events[..batch.count] {
            processed(event)?;
        }
        if !batch.mapped {
            report(
                Level::Warning,
                format!("Controller event {} not mapped.", input.describe()?),
            );
        } else if batch.count == 0 {
            report(
                Level::Info,
                format!("Controller event {} ignored.", input.describe()?),
            );
        }
        Ok(true)
    }

    pub fn identify_device(
        &mut self,
        input: InputEvent,
        bindings: &mut Bindings,
        name: &[u8],
    ) -> Result<(), String> {
        let assigned = bindings.assign(input.source, name)?;
        let id = input.source.key();
        if assigned.found {
            report(
                Level::Info,
                format!("Controller {id} assigned as: {}.", assigned.name),
            );
        } else {
            // SDL device names need not be UTF-8.
            let mut message = Vec::from(b"Controller ");
            message.extend_from_slice(name);
            message.extend_from_slice(format!(" {id} not found in controllers.xml. Please report a bug if this is a game controller.").as_bytes());
            report(Level::Warning, message);
        }
        self.dispatch_device(input, bindings)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::input::{
        bindings,
        ffi::{KeyPress, Modes},
        joystick_button, router,
    };

    #[test]
    fn only_a_new_source_needs_the_platform_name() {
        let mut router = router();
        let mut bindings = bindings();
        let event = joystick_button(12, 3, true, 123);
        assert!(!router.dispatch_device(event, &bindings).unwrap());
        router
            .identify_device(event, &mut bindings, b"USB \xff")
            .unwrap();
        assert!(router.dispatch_device(event, &bindings).unwrap());
        assert!(
            !router
                .dispatch_device(joystick_button(13, 3, true, 123), &bindings)
                .unwrap()
        );
    }

    #[test]
    fn repeating_a_mapped_key_still_consumes_it() {
        let mut router = router();
        let press = KeyPress {
            scancode: 40,
            down: true,
            modifiers: 0,
            shortcut: 0xc0,
            time: 123,
        };
        assert!(router.dispatch_key(press, Modes::default()).unwrap());
        assert!(router.dispatch_key(press, Modes::default()).unwrap());
        assert!(
            !router
                .dispatch_key(
                    KeyPress {
                        scancode: 0,
                        ..press
                    },
                    Modes::default()
                )
                .unwrap()
        );
    }
}
