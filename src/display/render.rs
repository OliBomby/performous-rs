//! Draw the scene exactly once. Anaglyph modes render the two views into
//! a shared buffer before combining them on the drawable surface.
use super::{
    composite_eye,
    ffi::{
        Attachment, Extent, Item, Layer, Matrix, Registry, RenderTarget, SceneLayer, StereoBuffer,
        Surface,
    },
    stereo,
};
use std::{cell::Cell, pin::Pin};

use super::ffi::{Diagnostic, Eye, StereoParams, Transforms};
use crate::graph::AssetResult;

#[cfg(test)]
mod tests;

pub(super) trait Images {
    fn ready(&self) -> bool;
    fn size(&self) -> Extent;
    fn allocate_image(&mut self, part: Attachment) -> AssetResult<()>;
    fn bind(&self);
    fn attach(&self, part: Attachment);
    fn unbind(&self);

    // Allocate both images before binding. A failed allocation leaves
    // the drawable selected and needs no unbind.
    fn allocate(&mut self) -> AssetResult<()> {
        self.allocate_image(Attachment::Color)?;
        self.allocate_image(Attachment::Depth)?;
        self.bind();
        self.attach(Attachment::Color);
        self.attach(Attachment::Depth);
        self.unbind();
        Ok(())
    }
}

impl Images for StereoBuffer {
    fn ready(&self) -> bool {
        !self.resource.is_null()
    }
    fn size(&self) -> Extent {
        self.size
    }
    fn allocate_image(&mut self, part: Attachment) -> AssetResult<()> {
        Ok(self
            .resource
            .pin_mut()
            .allocate(part, self.size, self.texture_program)?)
    }
    fn bind(&self) {
        self.resource.bind()
    }
    fn attach(&self, part: Attachment) {
        self.resource.attach(part)
    }
    fn unbind(&self) {
        self.resource.unbind()
    }
}

trait Target {
    type Buffer: Images;
    fn begin_draw(&mut self) -> AssetResult<bool>;
    fn present(&mut self) -> AssetResult<()>;
    fn layers(&mut self) -> &mut Transforms;
    fn sync_layers(&mut self, color_only: bool);
    fn release_texture(&mut self);
    fn notice(&mut self, message: &str);
    fn settings(&self) -> &Registry;
    fn viewport_array(&self) -> bool;
    fn setup(&mut self, params: &StereoParams, composite: bool) -> AssetResult<()>;
    fn direct(&mut self, split: bool) -> AssetResult<()>;
    fn draw_screen(&mut self) -> AssetResult<()>;
    fn draw_banners(&mut self, layer: SceneLayer) -> AssetResult<()>;
    fn buffer(&mut self) -> &mut Self::Buffer;
    fn make_buffer(&mut self, size: Extent) -> AssetResult<Self::Buffer>;
    fn render_buffer(&mut self, eye: Extent) -> AssetResult<()>;
    fn composite(&mut self, params: &StereoParams) -> AssetResult<()>;
    fn draw_eye(&mut self, eye: &Eye) -> AssetResult<()>;
}

impl Target for Pin<&mut RenderTarget> {
    type Buffer = StereoBuffer;
    fn begin_draw(&mut self) -> AssetResult<bool> {
        Ok(self.as_mut().begin_draw()?)
    }
    fn present(&mut self) -> AssetResult<()> {
        Ok(self.as_mut().present()?)
    }
    fn layers(&mut self) -> &mut Transforms {
        self.as_mut().layers()
    }
    fn sync_layers(&mut self, color_only: bool) {
        self.as_mut().sync_layers(color_only)
    }
    fn release_texture(&mut self) {
        self.as_mut().release_texture()
    }
    fn notice(&mut self, message: &str) {
        self.as_mut().overlay().banners.notice_text(message)
    }
    fn settings(&self) -> &Registry {
        self.as_ref().get_ref().settings()
    }
    fn viewport_array(&self) -> bool {
        self.as_ref().get_ref().viewport_array()
    }
    fn setup(&mut self, params: &StereoParams, composite: bool) -> AssetResult<()> {
        Ok(self.as_mut().setup(params, composite)?)
    }
    fn direct(&mut self, split: bool) -> AssetResult<()> {
        Ok(self.as_mut().direct(split)?)
    }
    fn draw_screen(&mut self) -> AssetResult<()> {
        let desktop = self.desktop();
        if !desktop.is_intro() {
            return desktop.draw();
        }
        super::report_gl(Diagnostic::Enter, "ScreenIntro::draw()", self.gl_error());
        let result = desktop.draw();
        super::report_gl(Diagnostic::Leave, "", self.gl_error());
        result
    }
    fn draw_banners(&mut self, layer: SceneLayer) -> AssetResult<()> {
        // A screen may render a nested loading frame. Borrow its resources
        // only after returning from the screen, never across that callback.
        let overlay = self.as_mut().overlay();
        overlay
            .banners
            .draw(overlay.art, overlay.painter, overlay.window, layer)
    }
    fn buffer(&mut self) -> &mut StereoBuffer {
        self.as_mut().buffer()
    }
    fn make_buffer(&mut self, size: Extent) -> AssetResult<StereoBuffer> {
        Ok(self.as_mut().make_buffer(size)?)
    }
    fn render_buffer(&mut self, eye: Extent) -> AssetResult<()> {
        Ok(self.as_mut().render_buffer(eye)?)
    }
    fn composite(&mut self, params: &StereoParams) -> AssetResult<()> {
        Ok(self.as_mut().composite(params)?)
    }
    fn draw_eye(&mut self, eye: &Eye) -> AssetResult<()> {
        Ok(self.as_mut().draw_eye(eye)?)
    }
}

impl Extent {
    pub fn stereo_buffer(&self) -> Self {
        Self {
            width: self.width,
            height: 2. * self.height,
        }
    }
}

enum Binding {
    None,
    Framebuffer,
    Texture,
}

struct Scope<'a, T: Target> {
    target: &'a mut T,
    layer: Layer,
    binding: Binding,
}

impl<'a, T: Target> Scope<'a, T> {
    fn push(target: &'a mut T, layer: Layer, matrix: &Matrix) -> Self {
        if target.layers().push(layer, matrix) {
            target.sync_layers(layer == Layer::Color);
        }
        Self {
            target,
            layer,
            binding: Binding::None,
        }
    }
}

impl<T: Target> Drop for Scope<'_, T> {
    fn drop(&mut self) {
        // Release the framebuffer texture after the last eye's color has
        // been restored and before restoring the outer projection.
        match self.binding {
            Binding::Framebuffer => self.target.buffer().unbind(),
            Binding::Texture => self.target.release_texture(),
            Binding::None => (),
        }
        if self.target.layers().pop(self.layer) {
            self.target.sync_layers(self.layer == Layer::Color);
        }
    }
}

// A screen callback can start a nested loading frame. Only the outer
// frame draws the active screen, while both draw their own overlays.
fn draw_scene(target: &mut impl Target, layer: SceneLayer) -> AssetResult<()> {
    if layer == SceneLayer::Screen {
        target.draw_screen()?;
    }
    target.draw_banners(layer)
}

pub fn render_window(mut target: Pin<&mut RenderTarget>, layer: SceneLayer) -> AssetResult<()> {
    render(&mut target, layer)
}

fn render(target: &mut impl Target, layer: SceneLayer) -> AssetResult<()> {
    let fullscreen = target.begin_draw()?;
    render_scene(target, layer, fullscreen)?;
    // A loading pass runs outside the frame loop. Present only after both
    // eyes have finished and the projection and texture scopes are gone.
    if layer == SceneLayer::Loading {
        target.present()?;
    }
    Ok(())
}

fn render_scene(target: &mut impl Target, layer: SceneLayer, fullscreen: bool) -> AssetResult<()> {
    let (requested, mode) = target.settings().read_group(
        ["graphic/stereo3d", "graphic/stereo3dtype"],
        |[enabled, kind]| Ok((enabled.flag()?, u32::from(kind.count()?))),
    )?;
    let supported = requested && target.viewport_array();
    thread_local! {
        static WARNED: Cell<bool> = const { Cell::new(false) };
    }
    let projection = super::projection(canvas().virtual_height(), 0., 0., 1.);
    let mut frame = Scope::push(target, Layer::Frustum, &projection);
    let target = &mut *frame.target;
    // A loading callback can draw another frame. Publish the warning
    // state before entering any native callbacks.
    let mut warned = WARNED.get();
    let pass = stereo(requested, supported, mode, fullscreen, &mut warned);
    WARNED.set(warned);
    if pass.warn {
        crate::logging::record(
            crate::logging::ffi::System::OPENGL,
            crate::logging::ffi::Level::Warning,
            b"Your GPU does not support Stereo3D mode (OpenGL extension ARB_viewport_array is required)",
        );
        target.notice("Your GPU does not support Stereo3D mode");
    }
    let separation = if pass.enabled {
        let percent = target
            .settings()
            .read("graphic/stereo3dseparation", Item::decimal)?;
        super::separation(true, percent)
    } else {
        0.
    };
    target.setup(&super::stereo_params(separation), pass.composite)?;
    if !pass.composite {
        target.direct(pass.enabled)?;
        return draw_scene(target, layer);
    }
    // Publish only a fully allocated pair of color and depth textures.
    // The slot belongs to the window and survives nested loading frames.
    if !target.buffer().ready() {
        let mut buffer = target.make_buffer(canvas().stereo_buffer())?;
        if !buffer.ready() {
            return Err("Missing stereo framebuffer".into());
        }
        buffer.allocate()?;
        *target.buffer() = buffer;
    }
    let buffer = target.buffer();
    buffer.bind();
    let mut eye = buffer.size();
    frame.binding = Binding::Framebuffer;
    eye.height *= 0.5;
    target.render_buffer(eye)?;
    draw_scene(target, layer)?;
    target.buffer().unbind();
    frame.binding = Binding::Texture;
    // A nested loading draw may have resized the canvas. Read its current
    // extent from the framebuffer again before positioning the two eyes.
    target.composite(&super::stereo_params(0.))?;
    let size = target.buffer().size();
    for right in [false, true] {
        let eye = composite_eye(mode, right, size);
        let color = Scope::push(target, Layer::Color, &eye.matrix);
        color.target.draw_eye(&eye)?;
    }
    Ok(())
}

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
