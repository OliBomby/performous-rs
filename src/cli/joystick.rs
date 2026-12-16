//! Keep the device tester on the SDL main thread. Drain the queue before
//! swapping, and remember the last raw axis sample across frame boundaries.
use super::{button, ffi::*, hat, keycode};
use crate::game::{EventSource, Source};
use crate::input::ffi::{JoyEvent, JoyKind};
use std::{pin::Pin, time::Duration};

trait DiagnosticWindow {
    fn input(&mut self) -> &mut EventSource;
    fn present(&mut self) -> crate::graph::AssetResult<()>;
}

#[cfg(feature = "desktop-sdl")]
impl DiagnosticWindow for crate::sdl::System {
    fn input(&mut self) -> &mut EventSource {
        &mut self.events
    }

    fn present(&mut self) -> crate::graph::AssetResult<()> {
        self.blank();
        self.swap();
        Ok(())
    }
}

#[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
impl DiagnosticWindow for Pin<&mut TestWindow> {
    fn input(&mut self) -> &mut EventSource {
        self.as_mut().events()
    }

    fn present(&mut self) -> crate::graph::AssetResult<()> {
        self.as_mut().blank()?;
        self.as_mut().swap()?;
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
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    if let Some(mut scripted) = app.as_mut().joystick_test()?.as_mut() {
        scripted.as_mut().scripted_start()?;
        return poll(app, &mut scripted);
    }
    #[cfg(feature = "desktop-sdl")]
    {
        let mut window = crate::game::diagnostic_window(&app)?;
        poll(app.as_mut(), &mut *window)
    }
    #[cfg(not(feature = "desktop-sdl"))]
    Ok(())
}

fn poll(
    mut app: Pin<&mut Application>,
    window: &mut impl DiagnosticWindow,
) -> crate::graph::AssetResult<()> {
    // SDL must be initialized before opening devices. Drop the ports
    // before tearing down the window on Escape, close or a polling error.
    let mut events = window.input();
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
        window.present()?;
        std::thread::sleep(Duration::from_millis(10));
        events = window.input();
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
