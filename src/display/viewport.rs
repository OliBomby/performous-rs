//! Drawable bounds and stereo options shared across nested draws.
use super::ffi::{Extent, Item, Matrix, Registry};
use std::cell::Cell;

#[cfg(any(feature = "desktop-sdl", test))]
pub(crate) fn shader_stereo(flag: &mut Item, supported: bool) -> Result<bool, String> {
    if !flag.flag()? {
        return Ok(false);
    }
    if supported {
        return Ok(true);
    }
    crate::logging::record(
        crate::logging::ffi::System::OPENGL,
        crate::logging::ffi::Level::Warning,
        b"Stereo3D was enabled but the 'GL_ARB_viewport_array' extension is unsupported; will now disable Stereo3D.",
    );
    flag.set_flag(false)?;
    Ok(false)
}

pub fn configured_background(settings: &Registry) -> Result<Matrix, String> {
    let (enabled, percent) = settings.stereo_settings()?;
    Ok(super::background(super::separation(enabled, percent)))
}

#[test]
fn the_background_follows_stereo_edits_and_replaced_settings() {
    use crate::settings::{blank_item, registry};
    let mut config = registry();
    let enabled = "graphic/stereo3d";
    let percent = "graphic/stereo3dseparation";
    *config.setup_item(enabled.into()) = blank_item("bool");
    assert!(configured_background(&config).is_err());
    *config.setup_item(percent.into()) = blank_item("float");
    let scale = |settings: &Registry| configured_background(settings).unwrap().values[0];
    let mono = scale(&config);
    config.setting(percent).edit().value.current.decimal = 25.;
    assert_eq!(scale(&config), mono);
    config.setting(enabled).edit().set_flag(true).unwrap();
    assert_eq!(scale(&config), super::background(0.025).values[0]);
    *config.setup_item(enabled.into()) = blank_item("bool");
    assert_eq!(scale(&config), mono);
}

#[test]
fn disabling_unsupported_stereo_updates_the_saved_flag_once() {
    let mut option = crate::settings::blank_item("bool");
    option.set_flag(true).unwrap();
    assert!(shader_stereo(&mut option, true).unwrap());
    assert!(option.flag().unwrap());
    assert!(!shader_stereo(&mut option, false).unwrap());
    assert!(!option.flag().unwrap());
    assert!(!shader_stereo(&mut option, true).unwrap());
}

// The active GL context and its nested loading frames share one canvas on
// the render thread. Copy the extent so a draw never holds a borrow across
// a screen callback, resize or shader reset.
thread_local! {
    static CANVAS: Cell<Extent> = const { Cell::new(Extent { width: 0., height: 0. }) };
}

pub(crate) fn canvas() -> Extent {
    CANVAS.get()
}

#[cfg(any(feature = "desktop-sdl", test))]
pub(super) fn set_canvas(extent: Extent) {
    CANVAS.set(extent);
}

#[cfg(any(feature = "desktop-sdl", test))]
pub(crate) fn select_viewports(width: i32, height: i32, split: bool) -> super::Viewports {
    let views = super::viewports(width, height, canvas(), split);
    set_canvas(views.canvas);
    views
}

#[cfg(any(feature = "desktop-sdl", test))]
pub(crate) enum Pass {
    Initialize,
    Direct,
    Split,
    Buffer(Extent),
}

#[cfg(any(feature = "desktop-sdl", test))]
pub(crate) fn draw_view(width: i32, height: i32, pass: Pass) -> super::ffi::DrawView {
    // The full-window viewport truncates half-pixel margins. Stereo uses
    // floating coordinates and must keep the HDMI gap or fractional split.
    let split = matches!(pass, Pass::Split);
    let views = select_viewports(width, height, split);
    let mut draw = super::ffi::DrawView {
        screen: super::ffi::Rect {
            x: views.x as i32,
            y: views.y as i32,
            width: views.eye.width as i32,
            height: views.eye.height as i32,
        },
        initialize: matches!(pass, Pass::Initialize),
        set_screen: !split,
        ..Default::default()
    };
    let (x, y, eye) = match pass {
        Pass::Direct | Pass::Initialize => return draw,
        Pass::Split => (views.x, views.y, views.eye),
        // The FBO may predate a resize of the drawable.
        Pass::Buffer(eye) => (0., eye.height, eye),
    };
    draw.set_eyes = true;
    draw.eyes = [x, y, eye.width, eye.height, 0., 0., eye.width, eye.height];
    draw
}

#[cfg(feature = "desktop-sdl")]
impl super::ffi::DrawView {
    pub(crate) fn apply(
        &self,
        surface: &super::ffi::Surface,
        painter: &crate::graph::ffi::Painter,
    ) -> super::ffi::ViewErrors {
        // The entry checkpoint includes texture selection, but excludes
        // the defaults installed only on initialization or shader reload.
        if self.initialize {
            surface.activate_main_texture();
        }
        let entry = painter.draw_error();
        if self.initialize {
            surface.clear_color(&[0., 0., 0., 1.]);
            surface.disable_culling();
            surface.enable_srgb();
        }
        painter.depth_test(false, false);
        if self.set_blend {
            painter.blend_func(&self.factors);
        }
        surface.enable_blend(true);
        let setup = painter.draw_error();
        let [bind, bound] = if self.bind {
            painter.use_program(self.program, false)
        } else {
            [0; 2]
        };
        if self.set_screen {
            surface.viewport(&self.screen);
        }
        if self.set_eyes {
            surface.eye_viewports(&self.eyes);
        }
        super::ffi::ViewErrors {
            entry,
            setup,
            bind,
            bound,
            finish: painter.draw_error(),
        }
    }
}

impl Extent {
    pub(crate) fn virtual_height(self) -> f32 {
        self.height / self.width
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;
    #[test]
    fn drawable_and_eye_viewports_keep_distinct_rounding_and_offsets() {
        set_canvas(super::super::drawable(2561, 720));
        let direct = draw_view(2561, 720, Pass::Direct);
        let initial = draw_view(2561, 720, Pass::Initialize);
        assert!(initial.initialize && !direct.initialize);
        assert_eq!(initial.screen, direct.screen);
        assert!(direct.set_screen && !direct.set_eyes);
        assert_eq!((direct.screen.x, direct.screen.width), (637, 1286));
        let eye = Extent {
            width: 800.,
            height: 600.,
        };
        let buffer = draw_view(2561, 720, Pass::Buffer(eye));
        assert!(buffer.set_screen && buffer.set_eyes);
        assert_eq!(buffer.screen, direct.screen);
        assert_eq!(buffer.eyes, [0., 600., 800., 600., 0., 0., 800., 600.]);
        set_canvas(super::super::drawable(1920, 2205));
        let split = draw_view(1920, 2205, Pass::Split);
        assert!(!split.set_screen && split.set_eyes);
        assert_eq!(split.eyes, [0., 1125., 1920., 1080., 0., 0., 1920., 1080.]);
        set_canvas(super::super::drawable(801, 601));
        let odd = draw_view(801, 601, Pass::Split);
        assert_eq!(odd.eyes, [0., 300.5, 801., 300.5, 0., 0., 801., 300.5]);
    }

    #[test]
    fn frame_packing_changes_the_active_canvas_until_resize() {
        set_canvas(super::super::drawable(1280, 1470));
        let packed = select_viewports(1280, 1470, true);
        assert_eq!(canvas(), packed.eye);
        assert_eq!(canvas().virtual_height(), 720. / 1280.);
        assert_eq!(select_viewports(1280, 1470, false).eye, packed.eye);
        set_canvas(super::super::drawable(800, 600));
        let split = select_viewports(800, 600, true);
        assert_eq!(split.eye.height, 300.);
        assert_eq!(canvas().virtual_height(), 0.75);
        assert_eq!(canvas().stereo_buffer().height, 1200.);
    }
}
