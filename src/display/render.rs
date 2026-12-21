//! Draw the scene exactly once. Anaglyph modes render the two views into
//! a shared buffer before combining them on the drawable surface.
#[cfg(any(test, performous_desktop))]
use super::ffi::Registry;
use super::{
    Eye, canvas, composite_eye,
    ffi::{Extent, Layer, Matrix, SceneLayer, StereoParams, Transforms},
    stereo,
};
#[cfg(feature = "desktop-sdl")]
use super::{Marker, Pass, ffi::Diagnostic};
use crate::settings;
use crate::{graph::AssetResult, shader::Change};
#[cfg(feature = "desktop-sdl")]
use crate::{shader::Program, textures::GlTexture};
use std::cell::Cell;
use std::ops::DerefMut;

#[cfg(test)]
mod tests;

// OpenGL attachment, unsized internal/external format and input type.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Attachment {
    target: u32,
    format: u32,
    element: u32,
}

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

struct Attachments<T> {
    // Drop in the original reverse order of construction.
    depth: T,
    color: T,
}

impl<T> Attachments<T> {
    fn image(&self, part: Attachment) -> &T {
        if part.target == Attachment::DEPTH.target {
            &self.depth
        } else {
            &self.color
        }
    }
}

// System drops the stereo target before its GL context. No frame or
// nested loading screen keeps a reference to the names between draws.
#[cfg(feature = "desktop-sdl")]
struct Framebuffer {
    surface: &'static super::ffi::Surface,
    id: u32,
    images: Attachments<GlTexture>,
}

#[cfg(feature = "desktop-sdl")]
#[derive(Default)]
pub(crate) struct StereoBuffer {
    resource: Option<Framebuffer>,
    pub(super) size: Extent,
}

#[cfg(feature = "desktop-sdl")]
impl Drop for Framebuffer {
    fn drop(&mut self) {
        self.surface.delete_buffer(self.id);
    }
}

#[cfg(feature = "desktop-sdl")]
impl StereoBuffer {
    fn allocated(&self) -> &Framebuffer {
        self.resource
            .as_ref()
            .expect("stereo framebuffer created before drawing")
    }
}

#[cfg(feature = "desktop-sdl")]
impl Images for StereoBuffer {
    fn ready(&self) -> bool {
        self.resource.is_some()
    }
    fn size(&self) -> Extent {
        self.size
    }
    fn allocate_image(&mut self, part: Attachment) -> AssetResult<()> {
        let buffer = self.allocated();
        buffer.images.image(part).allocate_base(
            self.size.width as i32,
            self.size.height as i32,
            part.format,
            part.element,
        );
        Ok(())
    }
    fn bind(&self) {
        let buffer = self.allocated();
        buffer.surface.bind_framebuffer(buffer.id)
    }
    fn attach(&self, part: Attachment) {
        let buffer = self.allocated();
        buffer
            .surface
            .attach(buffer.images.image(part).name(), part.target)
    }
    fn unbind(&self) {
        self.allocated().surface.bind_framebuffer(0)
    }
}

// Keep the bindings for the life of the SDL window. Read values again on
// every frame so menu edits take effect without recreating the context.
pub(crate) struct DisplaySettings {
    pub(crate) fullscreen: settings::Binding,
    stereo: settings::Binding,
    kind: settings::Binding,
    separation: settings::Binding,
}

impl DisplaySettings {
    #[cfg(any(test, performous_desktop))]
    pub(crate) fn new(registry: &Registry) -> Self {
        Self {
            fullscreen: registry.setting("graphic/fullscreen"),
            stereo: registry.setting("graphic/stereo3d"),
            kind: registry.setting("graphic/stereo3dtype"),
            separation: registry.setting("graphic/stereo3dseparation"),
        }
    }

    fn stereo_mode(&self) -> Result<(bool, u32), String> {
        let enabled = self.stereo.get();
        let kind = self.kind.get();
        Ok((enabled.flag()?, kind.count()?.into()))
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
    fn layers(&mut self) -> impl DerefMut<Target = Transforms>;
    fn sync_layers(&mut self, color_only: bool);
    fn bind_color(&mut self) -> AssetResult<Change>;
    fn restore_program(&mut self, saved: &Change);
    fn notice(&mut self, message: &str);
    fn settings(&mut self) -> &DisplaySettings;
    fn setup(&mut self, params: &StereoParams, composite: bool) -> AssetResult<()>;
    fn direct(&mut self, split: bool) -> AssetResult<()>;
    fn draw_screen(&mut self) -> AssetResult<()>;
    fn draw_banners(&mut self, layer: SceneLayer) -> AssetResult<()>;
    fn buffer(&mut self) -> impl DerefMut<Target = Self::Buffer>;
    fn make_buffer(&mut self, size: Extent) -> AssetResult<Self::Buffer>;
    fn render_buffer(&mut self, eye: Extent) -> AssetResult<()>;
    fn composite(&mut self, params: &StereoParams) -> AssetResult<()>;
    fn draw_eye(&mut self, eye: &Eye) -> AssetResult<()>;
}

#[cfg(feature = "desktop-sdl")]
use crate::menu::ffi::PanelHost;

#[cfg(feature = "desktop-sdl")]
impl PanelHost<'_> {
    pub(crate) fn render(&mut self, layer: SceneLayer) -> AssetResult<()> {
        render(self, layer)
    }

    fn report(&self, action: Diagnostic, label: &'static str) {
        super::report_gl(action, label, self.painter.draw_error());
    }

    fn scene_view(&mut self, pass: Pass) -> AssetResult<()> {
        let system = self.system;
        if matches!(pass, Pass::Buffer(_)) {
            system.blank();
        }
        let mut view = system.draw_view(pass);
        system
            .drawing
            .borrow_mut()
            .binding
            .prepare(&mut view, Program::Color);
        view.apply(system.surface, system.painter).report();
        Ok(())
    }
}

#[cfg(feature = "desktop-sdl")]
impl Target for PanelHost<'_> {
    type Buffer = StereoBuffer;
    fn begin_draw(&mut self) -> DisplayMode {
        let system = self.system;
        system.blank();
        super::report_gl(
            Diagnostic::Enter,
            "Window::render",
            self.painter.draw_error(),
        );
        DisplayMode {
            fullscreen: system.fullscreen(),
            viewport_array: system.viewport_array,
        }
    }
    fn end_draw(&mut self) {
        self.report(Diagnostic::Leave, "");
    }
    fn present(&mut self) -> AssetResult<()> {
        self.system.swap();
        Ok(())
    }
    fn layers(&mut self) -> impl DerefMut<Target = Transforms> {
        std::cell::RefMut::map(self.system.drawing.borrow_mut(), |state| &mut state.layers)
    }
    fn sync_layers(&mut self, color_only: bool) {
        self.painter
            .sync_layers(&mut self.system.drawing.borrow_mut(), color_only)
    }
    fn bind_color(&mut self) -> AssetResult<Change> {
        self.report(Diagnostic::Checkpoint, "Render to FBO");
        let painter = self.painter;
        let _check = painter.check(Marker::Texture);
        self.buffer().allocated().images.color.bind();
        Ok(painter.select(
            &mut self.system.drawing.borrow_mut(),
            Program::Texture,
            None,
        ))
    }
    fn restore_program(&mut self, saved: &Change) {
        self.painter
            .restore_program(&mut self.system.drawing.borrow_mut(), saved);
    }
    fn notice(&mut self, message: &str) {
        self.banners.notice_text(message)
    }
    fn settings(&mut self) -> &DisplaySettings {
        &self.system.settings
    }
    fn setup(&mut self, params: &StereoParams, composite: bool) -> AssetResult<()> {
        // A persistent uniform buffer serves every program. Invalidate
        // on a driver error so the next draw can retry the upload.
        let bits = params.bits();
        let system = self.system;
        let changed = system.stereo.get() != Some(bits);
        if changed {
            let mut drawing = system.drawing.borrow_mut();
            self.painter
                .blend(&mut drawing, crate::textures::ffi::Blend::Alpha);
            let offset = drawing.binding.handles.blocks.stereo;
            system.surface.setup(offset, params);
        }
        let error = self.painter.draw_error();
        if changed || error != 0 {
            system.stereo.set((error == 0).then_some(bits));
        }
        super::report_gl(Diagnostic::Checkpoint, "setup", error);
        if composite {
            self.report(Diagnostic::Checkpoint, "FBO");
        }
        Ok(())
    }
    fn direct(&mut self, split: bool) -> AssetResult<()> {
        let pass = if split { Pass::Split } else { Pass::Direct };
        self.scene_view(pass)
    }
    fn draw_screen(&mut self) -> AssetResult<()> {
        if !self.desktop.is_intro() {
            return self.draw();
        }
        self.report(Diagnostic::Enter, "ScreenIntro::draw()");
        let result = self.draw();
        self.report(Diagnostic::Leave, "");
        result
    }
    fn draw_banners(&mut self, layer: SceneLayer) -> AssetResult<()> {
        self.banners.draw(
            self.art,
            self.painter,
            &mut self.system.drawing.borrow_mut(),
            layer,
        )
    }
    fn buffer(&mut self) -> impl DerefMut<Target = StereoBuffer> {
        self.system.buffer.borrow_mut()
    }
    fn make_buffer(&mut self, size: Extent) -> AssetResult<StereoBuffer> {
        let surface = self.system.surface;
        let driver = self.painter.texture_driver();
        let color = GlTexture::new(driver);
        let depth = GlTexture::new(driver);
        Ok(StereoBuffer {
            resource: Some(Framebuffer {
                surface,
                id: surface.create_buffer(),
                images: Attachments { color, depth },
            }),
            size,
        })
    }
    fn render_buffer(&mut self, eye: Extent) -> AssetResult<()> {
        self.scene_view(Pass::Buffer(eye))
    }
    fn composite(&mut self, params: &StereoParams) -> AssetResult<()> {
        // Combining the eyes installs mono parameters, including after
        // a nested loading screen has changed the cached separation.
        let system = self.system;
        system.stereo.set(None);
        let mut view = system.draw_view(Pass::Direct);
        let binding = &mut system.drawing.borrow_mut().binding;
        binding.prepare(&mut view, Program::Texture);
        let offset = binding.handles.blocks.stereo;
        // The first eye replaces the destination. Preserve the view's
        // error checkpoints until the mono parameters have been restored.
        let errors = view.apply(system.surface, system.painter);
        system.surface.enable_blend(false);
        system.surface.setup(offset, params);
        errors.report();
        self.report(Diagnostic::Checkpoint, "FBO->FB setup");
        Ok(())
    }
    fn draw_eye(&mut self, eye: &Eye) -> AssetResult<()> {
        if eye.additive {
            let system = self.system;
            system.surface.enable_blend(true);
            self.painter.blend(
                &mut system.drawing.borrow_mut(),
                crate::textures::ffi::Blend::Additive,
            );
        }
        let painter = self.painter;
        let _check = painter.check(Marker::Quad);
        self.buffer().allocated().images.color.wrap(eye.quad.wrap);
        painter.quad_vertices(&eye.quad);
        Ok(())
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
    let (requested, mode) = target.settings().stereo_mode()?;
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
        let percent = target.settings().separation.get().decimal()?;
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
    let mut eye = {
        let buffer = target.buffer();
        buffer.bind();
        buffer.size()
    };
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
