//! Keep button delivery and the diagnostic for that delivery together.
//! The platform only looks up the device name on first contact.
use super::ffi::{JoyEvent, SourceType};
use super::hardware::MidiSession;
use super::{Bindings, GENERIC_UNASSIGNED, InputEvent, KeyPress, Modes, Router, SourceState};
use crate::encoding::ffi::Codecs;
use crate::logging::{
    ffi::{Level, System},
    record_message,
};

pub(super) fn report(level: Level, message: impl Into<Vec<u8>>) {
    record_message(System::CONTROLLERS, level, message);
}

fn processed(event: &InputEvent) -> Result<(), &'static str> {
    report(
        Level::Info,
        event.message("Processing controller event ", ".")?,
    );
    Ok(())
}

#[derive(Default)]
pub struct ControllerState {
    // Drop MIDI before releasing joystick references.
    midi: Option<MidiSession>,
    router: Router,
    bindings: Bindings,
    #[cfg(feature = "desktop-sdl")]
    joysticks: Option<Vec<sdl2::joystick::Joystick>>,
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
        state.joysticks = Some(crate::sdl::open_joysticks()?);
    }
    state.midi = MidiSession::open(settings)?;
    Ok(state)
}

impl ControllerState {
    pub fn router(&mut self) -> &mut Router {
        &mut self.router
    }

    fn joystick_label(&self, id: i32) -> Result<Vec<u8>, String> {
        #[cfg(feature = "desktop-sdl")]
        if let Some(joysticks) = &self.joysticks {
            return Ok(joysticks
                .iter()
                .find(|joystick| joystick.instance_id() as i32 == id)
                .map(super::joystick_name)
                .unwrap_or_default()
                .label());
        }
        #[cfg(not(feature = "desktop-sdl"))]
        let _ = id;
        Err("recorded events must not open live controller ports".into())
    }

    fn hardware(&mut self, input: InputEvent) -> Result<(), String> {
        if !self.router.dispatch_device(input, &self.bindings)? {
            let id = input.source.device as i32;
            let name = if input.source.kind == SourceType::MIDI {
                self.midi.as_ref().ok_or("Missing MIDI host")?.label(id)?
            } else {
                self.joystick_label(id)?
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
        while let Some(input) = self.midi.as_mut().and_then(|session| session.next(now)) {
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
                input.message("Controller event ", " not mapped.")?,
            );
        } else if batch.count == 0 {
            report(
                Level::Info,
                input.message("Controller event ", " ignored.")?,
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
