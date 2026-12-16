//! SDL and its window belong to the display thread. Drop the OpenGL context
//! before the native window, then release the subsystem references.
pub(crate) mod events;
use crate::display::{DisplaySettings, Pass, StereoBuffer, ffi::DrawView};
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
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "display"]
        type RenderTarget = crate::display::ffi::RenderTarget;
        include!("performous-core/src/game.rs.h");
        #[namespace = "notegraph"]
        type DrawState = crate::graph::DrawState;
        #[cfg(feature = "native-tests")]
        #[namespace = "desktop"]
        type EventSource = crate::game::EventSource;
        include!("performous-core/src/cli.rs.h");
        #[namespace = "menus"]
        type PanelHost = crate::menu::ffi::PanelHost;
        #[namespace = "cli"]
        type TestWindow = crate::cli::ffi::TestWindow;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        #[namespace = "desktop"]
        type FrameHost = crate::game::ffi::FrameHost;
    }
    struct WindowSetup<'a> {
        system: &'a mut System,
        surface: &'a Surface,
        title: &'a str,
    }

    // SAFETY: the hosts lend disjoint window fields on the GL thread.
    // The stateless surface never borrows the system or shader binding.
    // The borrow ends before drawing a screen or calling back into the target.
    // The RGB driver checks the full aligned extent before writing and
    // releases the exclusive pixel slice before returning.
    unsafe extern "C++" {
        fn read_rgb(width: i32, height: i32, pixels: &mut [u8]) -> bool;
        fn system(self: Pin<&mut RenderTarget>) -> &mut System;
        fn window_setup(self: Pin<&mut TestWindow>) -> WindowSetup<'_>;
        fn window_setup(self: Pin<&mut PanelHost>) -> WindowSetup<'_>;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        fn window_system(self: Pin<&mut FrameHost>) -> &mut System;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        fn system(self: Pin<&mut TestWindow>) -> &mut System;
    }
    extern "Rust" {
        #[derive(ExternType)]
        type System;
        fn draw_state(self: &mut System) -> &mut DrawState;
        fn report_fatal(exception: &[u8]);
        fn initialize(driver: UniquePtr<Driver>) -> Result<Box<System>>;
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

pub(crate) use ffi::WindowSetup;

pub struct System {
    // Field order releases the stereo textures, vertex buffers, shader
    // programs and driver while their original GL context is still current.
    pub(crate) drawing: crate::graph::DrawState,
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
            drawing: Default::default(),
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
    fn draw_state(&mut self) -> &mut crate::graph::DrawState {
        &mut self.drawing
    }

    #[cfg(feature = "native-tests")]
    fn events(&mut self) -> &mut crate::game::EventSource {
        &mut self.events
    }

    pub fn fullscreen(&self) -> bool {
        self.events.window.fullscreen
    }
}

impl WindowSetup<'_> {
    pub(crate) fn build_shaders(&mut self) -> crate::graph::AssetResult<()> {
        let system = &mut *self.system;
        // Invalidate pending draws before deleting any GL object, including
        // on a theme change that fails partway through compilation.
        system.drawing.binding.reset();
        system.stereo = None;
        system.programs.reset();
        let enabled = crate::display::shader_stereo(
            &mut crate::settings::desktop_settings()
                .setting("graphic/stereo3d")
                .edit(),
            system.viewport_array,
        )?;
        let assets = crate::assets::installation()?;
        let theme = crate::settings::desktop_settings().setting("game/theme");
        let theme = theme.get();
        let handles = system.programs.build(enabled, assets, theme.enum_name())?;
        let mut view = system.draw_view(Pass::Initialize);
        let binding = &mut system.drawing.binding;
        binding.handles = handles;
        binding.prepare(&mut view, crate::shader::Program::Color);
        self.surface
            .initialize_view(
                &view,
                &system.drawing.layers.current,
                binding.handles.blocks.lyrics,
                &crate::display::no_highlight(),
            )
            .report();
        Ok(())
    }

    pub(crate) fn start(mut self) -> crate::graph::AssetResult<()> {
        self.system.open(self.surface, self.title)?;
        self.build_shaders()?;
        self.system.apply_mode()?;
        if let Some(window) = self.system.window.as_mut() {
            window.show();
        }
        Ok(())
    }
}

impl System {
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
