//! Window creation and resize sequencing on the SDL thread.
use super::ffi::*;
#[cfg(feature = "desktop-sdl")]
use super::render::Images;
#[cfg(feature = "desktop-sdl")]
use super::{context, drawable, window_placement};
use crate::logging::{
    ffi::{Level, System},
    record,
};
#[cfg(feature = "desktop-sdl")]
use sdl2::{
    hint::{self, Hint},
    video::{FullscreenType, WindowBuildError},
};

#[cfg(feature = "desktop-sdl")]
impl Registry {
    fn window_settings(&self) -> Result<Rect, String> {
        let width = self.read("graphic/window_width", Item::integer)?;
        let height = self.read("graphic/window_height", Item::integer)?;
        let x = self.read("graphic/window_pos_x", Item::integer)?;
        let y = self.read("graphic/window_pos_y", Item::integer)?;
        Ok(Rect {
            x,
            y,
            width,
            height,
        })
    }
}

fn log(level: Level, message: String) {
    record(System::OPENGL, level, message.as_bytes());
}

fn with_attributes<T>(
    setup: &Context,
    mut set: impl FnMut(GlAttribute) -> bool,
    create: impl FnOnce() -> T,
    mut get: impl FnMut(u32, &mut i32) -> bool,
) -> T {
    for &attr in setup.attributes {
        if !set(attr) {
            log(
                Level::Warning,
                format!("Error setting GLattr {}", attr.label),
            );
        }
    }
    let result = create();
    // Check attributes after creating the context, including failure paths.
    for attr in setup.attributes.iter().rev() {
        let mut actual = 0;
        if !get(attr.id, &mut actual) || actual != attr.value {
            log(
                Level::Warning,
                format!(
                    "Error setting GLattr {}. Value requested={}, Value received={actual}",
                    attr.label, attr.value
                ),
            );
        }
    }
    result
}

#[cfg(any(feature = "desktop-sdl", test))]
fn logical_pixels(hint: &str) -> Result<bool, String> {
    // Window sizing, viewports and screenshots all use std::stoi(hint) == 1.
    crate::number::integer(hint.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']))
        .map(|value| value == 1)
        .map_err(|_| "stoi".to_owned())
}

fn dimensions((w, h): (i32, i32), (nw, nh): (i32, i32), canvas: Extent) -> String {
    let extra = if w != nw {
        format!(" (HiDPI {nw}x{nh})")
    } else {
        String::new()
    };
    format!(
        "Window size={w}x{h}{extra}, rendering in={}x{}.",
        canvas.width, canvas.height
    )
}

#[cfg(feature = "desktop-sdl")]
impl crate::sdl::System {
    fn create(&mut self, surface: &Surface, setup: &Context, title: &str) -> Result<(), String> {
        let requested = crate::settings::desktop_settings().window_settings()?;
        let count = self.video.num_video_displays().unwrap_or(-1);
        if count <= 0 {
            return Err(format!(
                "video/error: SDL_GetNumVideoDisplays failed: {}",
                sdl2::get_error()
            ));
        }
        let mut monitors = Vec::new();
        for index in 0..count {
            let rect = self
                .video
                .display_bounds(index)
                .map_err(|e| format!("video/error: SDL_GetDisplayBounds failed: {e}"))?;
            monitors.push(Rect {
                x: rect.x(),
                y: rect.y(),
                width: rect.width() as i32,
                height: rect.height() as i32,
            });
        }
        let placement = window_placement(&monitors, requested)?;
        let win = placement.window;
        if placement.moved {
            log(
                Level::Info,
                format!(
                    "Previous window position outside of current display set-up; resetting origin to: {},{}",
                    placement.origin_x, placement.origin_y
                ),
            );
        }
        if placement.resized {
            log(
                Level::Info,
                format!(
                    "Previous window size larger than current display set-up; resetting to: {}x{}",
                    win.width, win.height
                ),
            );
        }
        log(
            Level::Notice,
            format!(
                "Creating window, dimensions={}x{} on screen coordinates={},{}",
                win.width, win.height, win.x, win.y
            ),
        );
        let window = self
            .video
            .window(title, win.width as u32, win.height as u32)
            .position(win.x, win.y)
            .set_window_flags(setup.flags)
            .build()
            .map_err(|error| {
                let reason = match error {
                    WindowBuildError::SdlError(reason) => reason,
                    other => other.to_string(),
                };
                format!("SDL_CreateWindow failed: {reason}")
            })?;
        let context = window
            .gl_create_context()
            .map_err(|e| format!("SDL_GL_CreateContext failed with error: {e}"))?;
        self.context = Some(context);
        self.window = Some(window);
        if surface.version() < setup.version {
            return Err("Performous needs at least OpenGL 3.3+ Core profile to run.".into());
        }
        // A context's extension set is stable across resizes and theme changes.
        self.viewport_array = surface.viewport_array();
        crate::textures::set_anisotropy(surface.anisotropic());
        self.programs.get_mut().init_buffers();
        Ok(())
    }

    pub fn open(&mut self, surface: &Surface, title: &str) -> Result<(), String> {
        // SAFETY: the video subsystem is initialized on this thread. SDL
        // synchronously reads or fills one integer per attribute.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            safe fn SDL_GL_SetAttribute(id: u32, value: i32) -> i32;
            safe fn SDL_GL_GetAttribute(id: u32, value: &mut i32) -> i32;
        }
        let high_dpi = crate::settings::desktop_settings().read("graphic/highdpi", Item::flag)?;
        const DPI_HINT: &str = "SDL_HINT_VIDEO_HIGHDPI_DISABLED";
        self.joysticks.set_event_state(true);
        let setup = context(high_dpi);
        hint::set_with_priority(DPI_HINT, "0", &Hint::Default);
        with_attributes(
            &setup,
            |attr| SDL_GL_SetAttribute(attr.id, attr.value) == 0,
            || {
                if !high_dpi {
                    hint::set_with_priority(DPI_HINT, "1", &Hint::Override);
                }
                self.create(surface, &setup, title)
            },
            |id, value| SDL_GL_GetAttribute(id, value) == 0,
        )?;
        self.logical_pixels = logical_pixels(hint::get(DPI_HINT).as_deref().unwrap_or("0"))?;
        let window = self.window.as_mut().ok_or("SDL window unavailable")?;
        let _ = window.set_minimum_size(setup.min_width as u32, setup.min_height as u32);
        (self.events.window.x, self.events.window.y) = window.position();

        // These are driver strings. Preserve their bytes in the log.
        let context = self.context.as_ref().ok_or("OpenGL context unavailable")?;
        let mut info = Vec::new();
        for (field, label) in [
            (0x1f00, "GL_VENDOR"),
            (0x1f02, "GL_VERSION"),
            (0x1f01, "GL_RENDERER"),
        ] {
            info.extend_from_slice("\n             └---".as_bytes());
            info.extend_from_slice(label.as_bytes());
            info.extend_from_slice(b": ");
            info.extend_from_slice(surface.info(context, field));
            info.push(b'.');
        }
        record(System::OPENGL, Level::Info, &info);
        Ok(())
    }

    pub fn apply_mode(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let settings = crate::settings::desktop_settings();
        let fullscreen = self.settings.fullscreen.get().flag()?;
        let plan = self.events.window.resize(fullscreen);
        if !plan.update && !plan.toggle && !plan.restore {
            return Ok(());
        }
        let Some(window) = self.window.as_mut() else {
            return Ok(());
        };
        if plan.toggle {
            let mode = if fullscreen {
                "FULL SCREEN"
            } else {
                "WINDOWED"
            };
            log(Level::Info, format!("Toggle into {mode} MODE"));
            let mode = if fullscreen {
                FullscreenType::Desktop
            } else {
                FullscreenType::Off
            };
            if window.set_fullscreen(mode).is_err() {
                log(Level::Error, "SDL_SetWindowFullscreen error code=-1".into());
            }
        }
        if plan.restore {
            let mut win = settings.window_settings()?;
            win.x = self.events.window.x;
            win.y = self.events.window.y;
            log(
                Level::Debug,
                format!(
                    "Restoring window size={}x{} at position={},{}",
                    win.width, win.height, win.x, win.y
                ),
            );
            let _ = window.set_size(win.width as u32, win.height as u32);
            window.set_position(win.x.into(), win.y.into());
        }
        if !plan.update {
            return Ok(());
        }
        let (w, h) = window.size();
        let (width, height) = (w as i32, h as i32);
        self.video.sdl().mouse().show_cursor(!fullscreen);
        if fullscreen {
            self.video.disable_screen_saver();
        } else {
            self.video.enable_screen_saver();
            settings
                .setting("graphic/window_width")
                .edit()
                .set_integer(width)?;
            settings
                .setting("graphic/window_height")
                .edit()
                .set_integer(height)?;
            (self.events.window.x, self.events.window.y) = window.position();
        }
        let (nw, nh) = self.native_size();
        let canvas = drawable(nw, nh);
        log(Level::Info, dimensions((width, height), (nw, nh), canvas));
        super::viewport::set_canvas(canvas);
        let buffer = self.buffer.get_mut();
        if buffer.ready() {
            buffer.size = canvas.stereo_buffer();
            buffer.allocate()?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn checks_context_attributes_in_reverse_even_after_creation_fails() {
        let calls = RefCell::new(Vec::new());
        let setup = crate::display::context(true);
        let result = with_attributes(
            &setup,
            |attr| {
                calls.borrow_mut().push(attr.id);
                attr.id != 17
            },
            || {
                calls.borrow_mut().push(99);
                Err::<(), _>("SDL error")
            },
            |id, actual| {
                calls.borrow_mut().push(id);
                *actual = 0;
                id != 3
            },
        );
        assert_eq!(result, Err("SDL error"));
        let ids = setup.attributes.map(|attr| attr.id);
        assert_eq!(
            *calls.borrow(),
            ids.into_iter()
                .chain([99])
                .chain(ids.into_iter().rev())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn dpi_hint_uses_the_integer_prefix_instead_of_boolean_truthiness() {
        for hint in ["1", "01", "  +1px", "1.5", "\x0b1"] {
            assert_eq!(logical_pixels(hint), Ok(true), "{hint}");
        }
        for hint in ["0", "-1", "2", "10"] {
            assert_eq!(logical_pixels(hint), Ok(false), "{hint}");
        }
        for hint in ["", "false", "2147483648"] {
            assert!(logical_pixels(hint).is_err(), "{hint}");
        }
    }

    #[test]
    fn reports_hidpi_only_when_width_changes_and_keeps_cropped_size() {
        let size = crate::display::drawable(3000, 1200);
        assert_eq!(
            dimensions((1500, 600), (3000, 1200), size),
            "Window size=1500x600 (HiDPI 3000x1200), rendering in=2143x1200."
        );
        assert_eq!(
            dimensions((3000, 600), (3000, 1200), size),
            "Window size=3000x600, rendering in=2143x1200."
        );
    }
}
