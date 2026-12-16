//! Keep the device tester on the SDL main thread. Drain the queue before
//! swapping, and remember the last raw axis sample across frame boundaries.
use super::{button, ffi::*, hat, keycode};
use crate::game::{EventSource, Source};
use crate::input::ffi::{JoyEvent, JoyKind};
use std::{pin::Pin, time::Duration};

#[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
impl TestWindow {
    fn events(self: Pin<&mut Self>) -> &mut EventSource {
        &mut self.system().events
    }

    fn swap(self: Pin<&mut Self>) -> Result<(), Box<dyn std::error::Error>> {
        self.system().swap();
        Ok(())
    }
}

impl JoystickTest {
    pub fn joystick(&mut self, input: JoyEvent) -> String {
        let JoyEvent {
            kind,
            instance,
            index,
            value,
        } = input;
        match kind {
            JoyKind::Press => button(instance, index, value as u8),
            JoyKind::Axis => self.motion(instance, index, value),
            JoyKind::Hat => hat(instance, index, value as u8),
            _ => String::new(),
        }
    }
}

pub(super) fn run(mut app: Pin<&mut Application>) -> Result<(), Box<dyn std::error::Error>> {
    app.settings()
        .setting("graphic/fullscreen")
        .edit()
        .set_flag(false)?;
    app.settings()
        .setting("graphic/window_width")
        .edit()
        .set_integer(640)?;
    app.settings()
        .setting("graphic/window_height")
        .edit()
        .set_integer(360)?;
    let mut window = app.as_mut().joystick_test()?;
    let Some(mut window) = window.as_mut() else {
        return Ok(());
    };
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    let scripted = window.as_mut().scripted_start()?;
    #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
    let scripted = false;
    if !scripted {
        #[cfg(feature = "desktop-sdl")]
        window.as_mut().window_setup().start()?;
        #[cfg(not(feature = "desktop-sdl"))]
        return Err("Missing scripted joystick window".into());
    }
    // SDL must be initialized before opening devices. Drop the ports
    // before tearing down the window on Escape, close or a polling error.
    let mut events = window.as_mut().events();
    let mut controls = match &events.source {
        #[cfg(feature = "desktop-sdl")]
        Source::Live(_) => crate::input::controllers(app.codecs(), app.settings())?,
        #[cfg(any(test, feature = "native-tests", not(feature = "desktop-sdl")))]
        Source::Recorded(_) => crate::input::ControllerState::default(),
    };
    controls.router().enable_devices(true);
    let mut tester = JoystickTest::default();
    while tester.drain(
        || events.diagnostic(),
        |line| app.as_mut().print(false, line.as_bytes()),
    ) {
        window.as_mut().blank()?;
        window.as_mut().swap()?;
        std::thread::sleep(Duration::from_millis(10));
        events = window.as_mut().events();
    }
    Ok(())
}

impl JoystickTest {
    pub(crate) fn drain(
        &mut self,
        mut poll: impl FnMut() -> Diagnostic,
        mut print: impl FnMut(&str),
    ) -> bool {
        loop {
            let mut line = match poll() {
                Diagnostic::Close => return false,
                Diagnostic::Key(text) => text,
                Diagnostic::Joystick(event) => self.joystick(event),
                Diagnostic::Idle => return true,
                Diagnostic::Ignore => continue,
            };
            if !line.is_empty() {
                line.push('\n');
                print(&line);
            }
        }
    }
}

pub(crate) enum Diagnostic {
    Idle,
    Close,
    Key(String),
    Joystick(JoyEvent),
    Ignore,
}

impl Diagnostic {
    pub(crate) fn key(code: i32, name: &str, mods: u16) -> Self {
        if code == 41 {
            // SDL_SCANCODE_ESCAPE
            Self::Close
        } else {
            Self::Key(keycode(code, name, mods))
        }
    }
}

impl EventSource {
    fn diagnostic(&mut self) -> Diagnostic {
        match &mut self.source {
            #[cfg(feature = "desktop-sdl")]
            Source::Live(pump) => crate::sdl::events::diagnostic(pump.poll_event()),
            #[cfg(any(test, feature = "native-tests", not(feature = "desktop-sdl")))]
            Source::Recorded(events) => match events.next() {
                None => Diagnostic::Close,
                Some(event) if !event.present => Diagnostic::Idle,
                Some(event) if event.kind == 0x100 => Diagnostic::Close,
                Some(event) if event.kind == 0x300 => {
                    let end = event
                        .text
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(event.text.len());
                    let label = std::str::from_utf8(&event.text[..end]).unwrap_or("");
                    Diagnostic::key(event.code as i32, label, event.modifiers)
                }
                _ => Diagnostic::Ignore,
            },
        }
    }
}
