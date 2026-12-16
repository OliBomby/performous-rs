//! Draw the scene exactly once. Anaglyph modes render the two views into
//! a shared buffer before combining them on the drawable surface.
use super::{
    Eye, canvas, composite_eye,
    ffi::{
        Attachment, Extent, Item, Layer, Matrix, Registry, SceneLayer, StereoParams, Transforms,
    },
    stereo,
};
#[cfg(feature = "desktop-sdl")]
use crate::shader::Program;
use crate::{graph::AssetResult, shader::Change};
use std::cell::Cell;
#[cfg(feature = "desktop-sdl")]
use {
    super::{
        Pass, StereoBuffer,
        ffi::{Diagnostic, Marker, RenderTarget},
    },
    std::pin::Pin,
};

#[cfg(test)]
mod tests;

// OpenGL attachment, unsized internal/external format and input type.
// The driver receives the same tuple when creating and attaching an image.
impl Attachment {
    const COLOR: Self = Self {
        target: 0x8ce0,  // GL_COLOR_ATTACHMENT0
        format: 0x1908,  // GL_RGBA
        element: 0x1406, // GL_FLOAT
    };
    const DEPTH: Self = Self {
        target: 0x8d00,  // GL_DEPTH_ATTACHMENT
        format: 0x1902,  // GL_DEPTH_COMPONENT
        element: 0x1405, // GL_UNSIGNED_INT
    };
}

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
        self.allocate_image(Attachment::COLOR)?;
        self.allocate_image(Attachment::DEPTH)?;
        self.bind();
        self.attach(Attachment::COLOR);
        self.attach(Attachment::DEPTH);
        self.unbind();
        Ok(())
    }
}

#[cfg(feature = "desktop-sdl")]
impl Images for StereoBuffer {
    fn ready(&self) -> bool {
        !self.resource.is_null()
    }
    fn size(&self) -> Extent {
        self.size
    }
    fn allocate_image(&mut self, part: Attachment) -> AssetResult<()> {
        Ok(self.resource.pin_mut().allocate(part, self.size)?)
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

struct DisplayMode {
    fullscreen: bool,
    viewport_array: bool,
}

trait Target {
    type Buffer: Images;
    fn begin_draw(&mut self) -> DisplayMode;
    fn end_draw(&mut self);
    fn present(&mut self) -> AssetResult<()>;
    fn layers(&mut self) -> &mut Transforms;
    fn sync_layers(&mut self, color_only: bool);
    fn bind_color(&mut self) -> AssetResult<Change>;
    fn restore_program(&mut self, saved: &Change);
    fn notice(&mut self, message: &str);
    fn settings(&self) -> &Registry;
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

#[cfg(feature = "desktop-sdl")]
impl Target for Pin<&mut RenderTarget> {
    type Buffer = StereoBuffer;
    fn begin_draw(&mut self) -> DisplayMode {
        self.as_mut().clear();
        super::report_gl(Diagnostic::Enter, "Window::render", self.gl_error());
        let system = self.as_mut().system();
        DisplayMode {
            fullscreen: system.fullscreen(),
            viewport_array: system.viewport_array,
        }
    }
    fn end_draw(&mut self) {
        super::report_gl(Diagnostic::Leave, "", self.gl_error());
    }
    fn present(&mut self) -> AssetResult<()> {
        self.as_mut().system().swap();
        Ok(())
    }
    fn layers(&mut self) -> &mut Transforms {
        self.as_mut().layers()
    }
    fn sync_layers(&mut self, color_only: bool) {
        self.as_mut().sync_layers(color_only)
    }
    fn bind_color(&mut self) -> AssetResult<Change> {
        super::report_gl(Diagnostic::Checkpoint, "Render to FBO", self.gl_error());
        let state = self.as_mut().shader_state();
        let texture = state.handles.texture;
        let saved = state.select(texture);
        super::report_marker(Marker::Texture, self.gl_error());
        self.buffer().resource.bind_color();
        if saved.changed {
            self.as_mut().activate_program(texture);
        }
        super::report_marker(Marker::End, self.gl_error());
        Ok(saved)
    }
    fn restore_program(&mut self, saved: &Change) {
        let state = self.as_mut().shader_state();
        if state.restore(saved) {
            self.as_mut().restore_program(saved.previous);
        }
    }
    fn notice(&mut self, message: &str) {
        self.as_mut().overlay().banners.notice_text(message)
    }
    fn settings(&self) -> &Registry {
        self.as_ref().get_ref().settings()
    }
    fn setup(&mut self, params: &StereoParams, composite: bool) -> AssetResult<()> {
        // A persistent uniform buffer serves every program. Invalidate
        // on a driver error so the next draw can retry the upload.
        let bits = params.bits();
        let changed = self.as_mut().system().stereo != Some(bits);
        if changed {
            self.as_mut().setup(params)?;
        }
        let error = self.gl_error();
        if changed || error != 0 {
            self.as_mut().system().stereo = (error == 0).then_some(bits);
        }
        super::report_gl(Diagnostic::Checkpoint, "setup", error);
        if composite {
            super::report_gl(Diagnostic::Checkpoint, "FBO", self.gl_error());
        }
        Ok(())
    }
    fn direct(&mut self, split: bool) -> AssetResult<()> {
        let pass = if split { Pass::Split } else { Pass::Direct };
        let mut view = self.as_mut().system().draw_view(pass);
        self.as_mut()
            .shader_state()
            .prepare(&mut view, Program::Color);
        Ok(self.as_mut().view(&view)?)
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
        &mut self.as_mut().system().buffer
    }
    fn make_buffer(&mut self, size: Extent) -> AssetResult<StereoBuffer> {
        Ok(StereoBuffer {
            resource: self.as_mut().make_buffer()?,
            size,
        })
    }
    fn render_buffer(&mut self, eye: Extent) -> AssetResult<()> {
        self.as_mut().clear();
        let mut view = self.as_mut().system().draw_view(Pass::Buffer(eye));
        self.as_mut()
            .shader_state()
            .prepare(&mut view, Program::Color);
        Ok(self.as_mut().view(&view)?)
    }
    fn composite(&mut self, params: &StereoParams) -> AssetResult<()> {
        // Combining the eyes installs mono parameters, including after
        // a nested loading screen has changed the cached separation.
        let system = self.as_mut().system();
        system.stereo = None;
        let mut view = system.draw_view(Pass::Direct);
        self.as_mut()
            .shader_state()
            .prepare(&mut view, Program::Texture);
        self.as_mut().composite(&view, params)?;
        super::report_gl(Diagnostic::Checkpoint, "FBO->FB setup", self.gl_error());
        Ok(())
    }
    fn draw_eye(&mut self, eye: &Eye) -> AssetResult<()> {
        if eye.additive {
            self.as_mut().additive();
        }
        super::report_marker(Marker::Quad, self.gl_error());
        let result = self.buffer().resource.draw_color(&eye.quad);
        super::report_marker(Marker::End, self.gl_error());
        Ok(result?)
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
    Texture(Change),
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
        match &self.binding {
            Binding::Framebuffer => self.target.buffer().unbind(),
            Binding::Texture(saved) => self.target.restore_program(saved),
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

#[cfg(feature = "desktop-sdl")]
pub(crate) fn render_window(
    mut target: Pin<&mut RenderTarget>,
    layer: SceneLayer,
) -> AssetResult<()> {
    render(&mut target, layer)
}

fn render(target: &mut impl Target, layer: SceneLayer) -> AssetResult<()> {
    let display = target.begin_draw();
    let result = render_scene(target, layer, display);
    target.end_draw();
    result?;
    // A loading pass runs outside the frame loop. Present only after both
    // eyes have finished and the projection and texture scopes are gone.
    if layer == SceneLayer::Loading {
        target.present()?;
    }
    Ok(())
}

fn render_scene(
    target: &mut impl Target,
    layer: SceneLayer,
    display: DisplayMode,
) -> AssetResult<()> {
    let (requested, mode) = target.settings().read_group(
        ["graphic/stereo3d", "graphic/stereo3dtype"],
        |[enabled, kind]| Ok((enabled.flag()?, u32::from(kind.count()?))),
    )?;
    thread_local! {
        static WARNED: Cell<bool> = const { Cell::new(false) };
    }
    let projection = super::projection(canvas().virtual_height(), 0., 0., 1.);
    let mut frame = Scope::push(target, Layer::Frustum, &projection);
    let target = &mut *frame.target;
    // A loading callback can draw another frame. Publish the warning
    // state before entering any native callbacks.
    let mut warned = WARNED.get();
    let pass = stereo(
        requested,
        display.viewport_array,
        mode,
        display.fullscreen,
        &mut warned,
    );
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
    frame.binding = Binding::None;
    frame.binding = Binding::Texture(target.bind_color()?);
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
