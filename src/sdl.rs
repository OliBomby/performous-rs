//! SDL and its window belong to the display thread. Drop the OpenGL context
//! before the native window, then release the subsystem references.
pub(crate) mod events;
use crate::display::{ffi::Viewports, render_window};
use crate::logging::{
    ffi::{Level, System as Log},
    record,
};
use sdl2::{
    JoystickSubsystem, VideoSubsystem,
    joystick::Joystick,
    video::{GLContext, Window},
};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "desktop_sdl")]
mod ffi {
    extern "C++" {
        include!("performous-core/src/shader.rs.h");
        #[namespace = "shaders"]
        type Driver = crate::shader::ffi::Driver;
        #[namespace = "shaders"]
        type Handles = crate::shader::ffi::Handles;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "display"]
        type StereoBuffer = crate::display::ffi::StereoBuffer;
        #[namespace = "display"]
        type RenderTarget = crate::display::ffi::RenderTarget;
        #[namespace = "desktop"]
        #[cxx_name = "Layer"]
        type SceneLayer = crate::game::ffi::Layer;
        include!("performous-core/src/cli.rs.h");
        #[namespace = "cli"]
        type TestEvent = crate::cli::ffi::TestEvent;
        include!("performous-core/src/game.rs.h");
        #[namespace = "desktop"]
        type EventSource = crate::game::EventSource;
    }
    // SAFETY: the target only lends its window system on the GL thread.
    // The borrow ends before drawing a screen or calling back into the target.
    unsafe extern "C++" {
        fn system(self: Pin<&mut RenderTarget>) -> &mut System;
    }
    extern "Rust" {
        type System;
        fn render_window(target: Pin<&mut RenderTarget>, layer: SceneLayer) -> Result<()>;
        fn report_fatal(exception: &[u8]);
        fn initialize(driver: UniquePtr<Driver>) -> Result<Box<System>>;
        fn build_shaders(self: &mut System, surface: &Surface, handles: &mut Handles)
        -> Result<()>;
        fn start(
            self: &mut System,
            surface: &Surface,
            title: &str,
            handles: &mut Handles,
        ) -> Result<()>;
        fn apply_mode(self: &mut System, settings: &Registry) -> Result<()>;
        fn events(self: &mut System) -> &mut EventSource;
        fn poll_test(self: &mut System) -> TestEvent;
        fn buffer(self: &mut System) -> &mut StereoBuffer;
        fn swap(self: &System);
        fn screenshot(self: &System, surface: &Surface) -> Result<()>;
    }
}

pub struct System {
    // Field order releases the stereo textures, vertex buffers, shader
    // programs and driver while their original GL context is still current.
    buffer: ffi::StereoBuffer,
    pub(crate) programs: Box<crate::shader::Programs>,
    pub(crate) context: Option<GLContext>,
    pub(crate) window: Option<Window>,
    pub(crate) events: crate::game::EventSource,
    pub(crate) joysticks: JoystickSubsystem,
    pub(crate) video: VideoSubsystem,
    pub(crate) logical_pixels: bool,
}

pub fn initialize(driver: cxx::UniquePtr<ffi::Driver>) -> Result<Box<System>, String> {
    let open = || -> Result<_, String> {
        let sdl = sdl2::init()?;
        let video = sdl.video()?;
        let joysticks = sdl.joystick()?;
        Ok(Box::new(System {
            events: crate::game::EventSource {
                source: crate::game::Source::Live(sdl.event_pump()?),
                window: crate::display::window_state(),
            },
            buffer: ffi::StereoBuffer {
                resource: cxx::UniquePtr::null(),
                texture_program: 0,
                size: Default::default(),
            },
            programs: crate::shader::programs(driver)?,
            context: None,
            window: None,
            joysticks,
            video,
            logical_pixels: false,
        }))
    };
    open().map_err(|error| format!("SDL_Init failed: {error}"))
}

impl System {
    fn events(&mut self) -> &mut crate::game::EventSource {
        &mut self.events
    }

    pub fn fullscreen(&self) -> bool {
        self.events.window.fullscreen
    }
    pub(crate) fn buffer(&mut self) -> &mut ffi::StereoBuffer {
        &mut self.buffer
    }
    pub fn build_shaders(
        &mut self,
        surface: &ffi::Surface,
        handles: &mut ffi::Handles,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Draw calls keep a compact copy. Never leave deleted IDs there
        // when a theme fails to compile or link.
        *handles = ffi::Handles::default();
        self.buffer.texture_program = 0;
        self.programs.reset();
        let enabled = crate::display::shader_stereo(
            &mut surface.settings().setting("graphic/stereo3d").edit(),
            surface,
        )?;
        let assets = crate::assets::installation()?;
        let theme = surface.settings().setting("game/theme");
        let theme = theme.get();
        *handles =
            self.programs
                .build(enabled, surface.uniform_blocks(), assets, theme.enum_name())?;
        self.buffer.texture_program = handles.texture;
        // Compute the loading viewport here. The native GL calls must not
        // borrow this System again while a shader reset is in progress.
        let views = self.viewports(false);
        surface.initialize_view(&views, handles.color)?;
        Ok(())
    }

    fn start(
        &mut self,
        surface: &ffi::Surface,
        title: &str,
        handles: &mut ffi::Handles,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.open(surface, title)?;
        self.build_shaders(surface, handles)?;
        self.apply_mode(surface.settings())?;
        if let Some(window) = self.window.as_mut() {
            window.show();
        }
        Ok(())
    }
    pub fn swap(&self) {
        if let Some(window) = self.window.as_ref() {
            window.gl_swap_window();
        }
    }
    pub(crate) fn native_size(&self) -> (i32, i32) {
        let size = match self.window.as_ref() {
            Some(window) if self.logical_pixels => window.size(),
            Some(window) => window.drawable_size(),
            None => (0, 0),
        };
        (size.0 as i32, size.1 as i32)
    }

    pub(crate) fn viewports(&self, split: bool) -> Viewports {
        let (width, height) = self.native_size();
        crate::display::select_viewports(width, height, split)
    }

    fn screenshot(&self, surface: &ffi::Surface) -> Result<(), Box<dyn std::error::Error>> {
        let (width, height) = self.native_size();
        let mut frame = crate::image::Screenshot::new(width, height)?;
        surface.read_rgb(&mut frame);
        let paths = crate::assets::locations();
        let path = frame.save(&paths.home.bytes)?;
        let mut line = b"Screenshot taken, file=".to_vec();
        line.extend(paths.label_bytes(&path)?);
        line.extend(format!(" ({width}x{height}).").bytes());
        record(Log::OPENGL, Level::Info, &line);
        Ok(())
    }
}

pub(crate) fn open_joysticks(
    ports: &crate::input::ffi::ControllerHost,
) -> Result<Vec<Joystick>, String> {
    // The Rust SDL binding shares the window's initialized subsystem and
    // releases each joystick with the controller state that opened it.
    let subsystem = sdl2::init()?.joystick()?;
    let mut handles = Vec::new();
    let mut id = 0;
    while id < subsystem.num_joysticks().unwrap_or(0) {
        match subsystem.open(id) {
            Ok(joystick) => {
                // SDL's event ID differs from the enumeration slot after hotplug.
                let label = ports
                    .joystick_name(joystick.instance_id() as i32)
                    .map_err(|error| error.to_string())?
                    .label();
                let mut message = format!("Joystick {id} opened: ").into_bytes();
                message.extend_from_slice(&label);
                message.extend_from_slice(
                    format!(
                        " ({} buttons, {} axes, {} hats, {} balls.)",
                        joystick.num_buttons(),
                        joystick.num_axes(),
                        joystick.num_hats(),
                        joystick.num_balls()
                    )
                    .as_bytes(),
                );
                record(Log::CONTROLLERS, Level::Info, &message);
                handles.push(joystick);
            }
            Err(error) => {
                let reason = match error {
                    sdl2::IntegerOrSdlError::SdlError(message) => message,
                    other => other.to_string(),
                };
                record(
                    Log::CONTROLLERS,
                    Level::Warning,
                    format!("Joystick {id} could not be opened: {reason}").as_bytes(),
                );
            }
        }
        id += 1;
    }
    Ok(handles)
}

/// SDL also supports a windowless error box during early initialization.
/// Keep raw library diagnostics in the file, converting only for display.
pub(crate) fn report_fatal(exception: &[u8]) {
    use sdl2::messagebox::{MessageBoxFlag, show_simple_message_box};
    use std::io::Write;
    if !crate::logging::fatal(exception) {
        let mut err = std::io::stderr().lock();
        let _ = err.write_all(b"FATAL ERROR: ");
        let _ = err.write_all(exception);
        let _ = err.write_all(b"\n");
        let _ = err.flush();
    }
    let text = format!(
        "{}\nIf you think this is a bug in Performous, please report it at \n  https://github.com/performous/performous/issues",
        String::from_utf8_lossy(exception)
    );
    let _ = show_simple_message_box(MessageBoxFlag::ERROR, "FATAL ERROR", &text, None);
}
