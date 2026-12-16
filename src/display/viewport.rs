//! Drawable bounds and stereo options shared across nested draws.
use super::ffi::{Extent, Item, Matrix, Registry, Surface};
use std::cell::Cell;

fn check_stereo(flag: &mut Item, supported: impl FnOnce() -> bool) -> Result<bool, String> {
    if !flag.flag()? {
        return Ok(false);
    }
    if supported() {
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

pub fn shader_stereo(flag: &mut Item, surface: &Surface) -> Result<bool, String> {
    check_stereo(flag, || surface.viewport_array())
}

fn configured_separation(settings: &Registry) -> Result<f32, String> {
    let enabled = settings.read("graphic/stereo3d", Item::flag)?;
    let value = settings.read("graphic/stereo3dseparation", Item::decimal)?;
    Ok(super::separation(enabled, value))
}

pub fn configured_background(settings: &Registry) -> Result<Matrix, String> {
    Ok(super::background(configured_separation(settings)?))
}

#[test]
fn disabling_unsupported_stereo_updates_the_saved_flag_once() {
    let mut option = crate::settings::blank_item("bool");
    option.set_flag(true).unwrap();
    assert!(check_stereo(&mut option, || true).unwrap());
    assert!(option.flag().unwrap());
    assert!(!check_stereo(&mut option, || false).unwrap());
    assert!(!option.flag().unwrap());
    assert!(!check_stereo(&mut option, || panic!("disabled stereo queried the driver")).unwrap());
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

impl Extent {
    pub(crate) fn virtual_height(self) -> f32 {
        self.height / self.width
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;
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
