//! SDL and its window belong to the display thread. Drop the OpenGL context
//! before the native window, then release the subsystem references.
pub(crate) mod events;
use crate::display::{DisplaySettings, Pass, StereoBuffer, ffi::DrawView, render_window};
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
        type Binding = crate::shader::ffi::Binding;
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "display"]
        type RenderTarget = crate::display::ffi::RenderTarget;
        #[namespace = "desktop"]
        #[cxx_name = "Layer"]
        type SceneLayer = crate::game::ffi::Layer;
        include!("performous-core/src/game.rs.h");
        #[cfg(feature = "native-tests")]
        #[namespace = "desktop"]
        type EventSource = crate::game::EventSource;
        include!("performous-core/src/cli.rs.h");
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        #[namespace = "cli"]
        type TestWindow = crate::cli::ffi::TestWindow;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        #[namespace = "desktop"]
        type FrameHost = crate::game::ffi::FrameHost;
        #[namespace = "desktop"]
        type Desktop = crate::game::Desktop;
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
    }
    // SAFETY: the target only lends its window system on the GL thread.
    // The borrow ends before drawing a screen or calling back into the target.
    // The RGB driver checks the full aligned extent before writing and
    // releases the exclusive pixel slice before returning.
    unsafe extern "C++" {
        fn read_rgb(width: i32, height: i32, pixels: &mut [u8]) -> bool;
        fn system(self: Pin<&mut RenderTarget>) -> &mut System;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        fn window_system(self: Pin<&mut FrameHost>) -> &mut System;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        fn system(self: Pin<&mut TestWindow>) -> &mut System;
    }
    extern "Rust" {
        #[derive(ExternType)]
        type System;
        fn render_window(
            target: Pin<&mut RenderTarget>,
            desktop: &Desktop,
            painter: &Painter,
            layer: SceneLayer,
        ) -> Result<()>;
        fn report_fatal(exception: &[u8]);
        fn initialize(driver: UniquePtr<Driver>) -> Result<Box<System>>;
        fn build_shaders(self: &mut System, surface: &Surface, binding: &mut Binding)
        -> Result<()>;
        fn start(
            self: &mut System,
            surface: &Surface,
            title: &str,
            binding: &mut Binding,
        ) -> Result<()>;
        #[cfg(feature = "native-tests")]
        fn apply_mode(self: &mut System) -> Result<()>;
        #[cfg(feature = "native-tests")]
        fn events(self: &mut System) -> &mut EventSource;
        #[cfg(feature = "native-tests")]
        fn swap(self: &System);
        #[cfg(feature = "native-tests")]
        fn screenshot(self: &System) -> Result<()>;
    }
}

pub struct System {
    // Field order releases the stereo textures, vertex buffers, shader
    // programs and driver while their original GL context is still current.
    pub(crate) settings: DisplaySettings,
    pub(crate) buffer: StereoBuffer,
    pub(crate) stereo: Option<[u32; 4]>,
    pub(crate) programs: Box<crate::shader::Programs>,
    pub(crate) context: Option<GLContext>,
    pub(crate) viewport_array: bool,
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
            settings: DisplaySettings::new(crate::settings::desktop_settings()),
            stereo: None,
            buffer: StereoBuffer {
                resource: cxx::UniquePtr::null(),
                sampler: Default::default(),
                size: Default::default(),
            },
            programs: crate::shader::programs(driver)?,
            context: None,
            viewport_array: false,
            window: None,
            joysticks,
            video,
            logical_pixels: false,
        }))
    };
    open().map_err(|error| format!("SDL_Init failed: {error}"))
}

impl System {
    #[cfg(feature = "native-tests")]
    fn events(&mut self) -> &mut crate::game::EventSource {
        &mut self.events
    }

    pub fn fullscreen(&self) -> bool {
        self.events.window.fullscreen
    }
    pub fn build_shaders(
        &mut self,
        surface: &ffi::Surface,
        binding: &mut ffi::Binding,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Invalidate pending draws before deleting any GL object, including
        // on a theme change that fails partway through compilation.
        binding.reset();
        self.stereo = None;
        self.programs.reset();
        let enabled = crate::display::shader_stereo(
            &mut crate::settings::desktop_settings()
                .setting("graphic/stereo3d")
                .edit(),
            self.viewport_array,
        )?;
        let assets = crate::assets::installation()?;
        let theme = crate::settings::desktop_settings().setting("game/theme");
        let theme = theme.get();
        binding.handles = self.programs.build(enabled, assets, theme.enum_name())?;
        // Compute the loading viewport here. The native GL calls must not
        // borrow this System again while a shader reset is in progress.
        let mut view = self.draw_view(Pass::Initialize);
        binding.prepare(&mut view, crate::shader::Program::Color);
        surface.initialize_view(
            &view,
            binding.handles.blocks.lyrics,
            &crate::display::no_highlight(),
        )?;
        Ok(())
    }

    pub(crate) fn start(
        &mut self,
        surface: &ffi::Surface,
        title: &str,
        binding: &mut ffi::Binding,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.open(surface, title)?;
        self.build_shaders(surface, binding)?;
        self.apply_mode()?;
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

    pub(crate) fn draw_view(&self, pass: Pass) -> DrawView {
        let (width, height) = self.native_size();
        crate::display::draw_view(width, height, pass)
    }

    pub(crate) fn screenshot(&self) -> Result<(), Box<dyn std::error::Error>> {
        let (width, height) = self.native_size();
        let mut frame = crate::image::Screenshot::new(width, height)?;
        if !ffi::read_rgb(width, height, frame.pixels()) {
            return Err("Invalid screenshot buffer".into());
        }
        let paths = crate::assets::locations();
        let path = frame.save(&paths.home.bytes)?;
        let mut line = b"Screenshot taken, file=".to_vec();
        line.extend(paths.label_bytes(&path)?);
        line.extend(format!(" ({width}x{height}).").bytes());
        record(Log::OPENGL, Level::Info, &line);
        Ok(())
    }
}

pub(crate) fn open_joysticks() -> Result<Vec<Joystick>, String> {
    // The Rust SDL binding shares the window's initialized subsystem and
    // releases each joystick with the controller state that opened it.
    let subsystem = sdl2::init()?.joystick()?;
    let mut handles = Vec::new();
    let mut id = 0;
    while id < subsystem.num_joysticks().unwrap_or(0) {
        match subsystem.open(id) {
            Ok(joystick) => {
                // SDL's event ID differs from the enumeration slot after hotplug.
                let label = crate::input::ffi::joystick_name(joystick.instance_id() as i32)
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
