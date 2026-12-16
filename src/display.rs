//! Window placement, drawable bounds, stereo eye selection and projection.
//! Matrix elements follow GLM's column-major order and single-precision arithmetic.
mod context;
#[cfg(any(feature = "desktop-sdl", test))]
mod render;
mod viewport;
#[cfg(feature = "desktop-sdl")]
pub(crate) use render::render_window;
pub(crate) use viewport::canvas;
#[cfg(feature = "desktop-sdl")]
pub(crate) use viewport::{Pass, draw_view};
#[cfg(any(feature = "desktop-sdl", test))]
mod surface;
pub use context::{composite_eye, context, window_placement};
pub use viewport::configured_background;
#[cfg(feature = "desktop-sdl")]
pub(crate) use viewport::shader_stereo;
mod window;
pub use window::window_state;
mod transforms;
pub use transforms::{
    cover_transform, diagonal, hue_rotation, neck_transform, positioned, scale, star_transform,
    transforms, translation,
};
mod uniforms;
pub(crate) use uniforms::report_marker;
use uniforms::report_step;
pub use uniforms::{
    dance_note, diagnostic, no_highlight, report_gl, stereo_params, uniforms, vertex_layout,
};

use ffi::{Extent, Matrix, Placement, Rect, Stereo, Viewports};

pub struct Eye {
    pub matrix: Matrix,
    pub quad: crate::textures::ffi::Quad,
    pub additive: bool,
}

#[cfg(feature = "desktop-sdl")]
pub(crate) struct StereoBuffer {
    pub(crate) resource: cxx::UniquePtr<ffi::Framebuffer>,
    pub(crate) size: Extent,
}

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "display")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Item = crate::settings::ffi::Item;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        include!("performous-core/src/image.rs.h");
        #[namespace = "images"]
        type Screenshot = crate::image::Screenshot;
        include!("performous-core/src/textures.rs.h");
        #[namespace = "textures"]
        type Quad = crate::textures::ffi::Quad;
    }

    // SAFETY: the surface and render target are stack adapters on the
    // display thread. Each render, including a nested loading screen,
    // gets its own target. No Rust borrow escapes these callbacks.
    unsafe extern "C++" {
        include!("surfacehost.hh");
        #[namespace = "desktop"]
        #[cxx_name = "Layer"]
        type SceneLayer = crate::game::ffi::Layer;
        type Framebuffer;
        fn bind(self: &Framebuffer);
        fn bind_color(self: &Framebuffer);
        fn draw_color(self: &Framebuffer, quad: &Quad) -> Result<()>;
        fn unbind(self: &Framebuffer);
        fn allocate(self: Pin<&mut Framebuffer>, part: Attachment, size: Extent) -> Result<()>;
        fn attach(self: &Framebuffer, part: Attachment);
        #[namespace = "desktop"]
        type Desktop = crate::game::Desktop;
        #[namespace = "desktop"]
        type Banners = crate::game::Banners;
        #[namespace = "desktop"]
        type BannerArt = crate::game::BannerArt;
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[namespace = ""]
        type Window = crate::graph::ffi::Window;
        type RenderTarget;
        fn clear(self: Pin<&mut RenderTarget>);
        // Only borrow the stack for one push or pop. A draw callback may
        // render another frame on the same window and transform stack.
        fn layers(self: Pin<&mut RenderTarget>) -> &mut Transforms;
        fn sync_layers(self: Pin<&mut RenderTarget>, color_only: bool);
        fn activate_program(self: Pin<&mut RenderTarget>, program: u32);
        fn restore_program(self: Pin<&mut RenderTarget>, program: u32);
        fn desktop(self: &RenderTarget) -> &Desktop;
        fn overlay(self: Pin<&mut RenderTarget>) -> Overlay<'_>;
        fn gl_error(self: &RenderTarget) -> u32;
        fn settings(self: &RenderTarget) -> &Registry;
        fn setup(self: Pin<&mut RenderTarget>, params: &StereoParams) -> Result<()>;
        fn view(self: Pin<&mut RenderTarget>, view: &DrawView) -> Result<()>;
        fn make_buffer(self: Pin<&mut RenderTarget>) -> Result<UniquePtr<Framebuffer>>;
        fn composite(
            self: Pin<&mut RenderTarget>,
            view: &DrawView,
            params: &StereoParams,
        ) -> Result<()>;
        fn additive(self: Pin<&mut RenderTarget>);
        type Surface;
        fn set_attribute(self: &Surface, id: u32, value: i32) -> bool;
        fn get_attribute(self: &Surface, id: u32, value: &mut i32) -> bool;
        fn settings(self: &Surface) -> &Registry;
        fn extensions(self: &Surface) -> Extensions;
        fn gl_version(self: &Surface) -> i32;
        fn initialize_view(
            self: &Surface,
            view: &DrawView,
            lyrics_offset: usize,
            colors: &LyricColors,
        ) -> Result<()>;
        fn gl_info(self: &Surface, field: u32) -> Result<Vec<u8>>;
        fn read_rgb(self: &Surface, frame: &mut Screenshot);
    }

    struct Extensions {
        viewport_array: bool,
        anisotropic: bool,
    }

    #[derive(Debug, Copy, Clone)]
    struct GlAttribute {
        id: u32,
        value: i32,
        label: &'static str,
    }

    struct Context {
        attributes: [GlAttribute; 12],
        flags: u32,
        min_width: i32,
        min_height: i32,
        version: i32,
    }

    #[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
    struct Rect {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }
    #[derive(Debug)]
    struct WindowState {
        x: i32,
        y: i32,
        fullscreen: bool,
        pending: bool,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum WindowAction {
        Ignore,
        SavePosition,
        Maximize,
        Restore,
    }
    #[derive(Debug)]
    struct Resize {
        toggle: bool,
        restore: bool,
        update: bool,
    }
    #[derive(Debug, Default)]
    struct Placement {
        window: Rect,
        moved: bool,
        resized: bool,
        origin_x: i32,
        origin_y: i32,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    struct Attachment {
        target: u32,
        format: u32,
        element: u32,
    }

    struct Overlay<'a> {
        banners: &'a mut Banners,
        art: &'a mut BannerArt,
        painter: &'a Painter,
        window: Pin<&'a mut Window>,
    }

    #[derive(Debug, Default, PartialEq, Clone, Copy)]
    struct Extent {
        width: f32,
        height: f32,
    }
    #[derive(Debug, Default)]
    struct Viewports {
        canvas: Extent,
        eye: Extent,
        x: f32,
        y: f32,
    }
    #[derive(Debug, Default)]
    struct DrawView {
        program: u32,
        bind: bool,
        initialize: bool,
        screen: Rect,
        // Two contiguous XYWH rectangles for the viewport array.
        eyes: [f32; 8],
        set_screen: bool,
        set_eyes: bool,
    }
    #[derive(Debug, Default)]
    struct Stereo {
        enabled: bool,
        warn: bool,
        composite: bool,
    }
    #[derive(Clone, Copy, Debug, Default)]
    struct Matrix {
        values: [f32; 16],
    }
    #[derive(PartialEq, Eq)]
    enum Layer {
        Model,
        Projection,
        Frustum,
        Color,
    }
    struct Transforms {
        current: Matrices,
        projections: Vec<Matrix>,
        models: Vec<Matrix>,
        colors: Vec<Matrix>,
    }
    struct Attribute {
        components: i32,
        offset: usize,
    }
    struct VertexLayout {
        stride: i32,
        attributes: [Attribute; 4],
    }
    #[derive(Debug, Default, Clone, Copy)]
    struct Uniforms {
        color: usize,
        stereo: usize,
        lyrics: usize,
        dance: usize,
        size: usize,
    }
    #[derive(Default)]
    struct Matrices {
        projection: Matrix,
        model_view: Matrix,
        normal: Matrix,
        color: Matrix,
    }
    struct StereoParams {
        separation: f32,
        depth: f32,
        padding: [f32; 2],
    }
    struct LyricColors {
        fill: [f32; 4],
        stroke: [f32; 4],
        new_fill: [f32; 4],
        new_stroke: [f32; 4],
    }
    #[derive(Clone, Copy)]
    struct DanceNote {
        kind: i32,
        glow: f32,
        clock: f32,
        scale: f32,
        position: [f32; 2],
        padding: [f32; 2],
    }
    #[derive(PartialEq, Eq)]
    enum Diagnostic {
        Enter,
        Checkpoint,
        Leave,
    }
    #[derive(PartialEq, Eq)]
    enum Marker {
        View,
        Quad,
        Texture,
        Guitar,
        Setup,
        Bound,
        Wrap,
        End,
    }
    extern "Rust" {
        fn translation(x: f32, y: f32, z: f32) -> Matrix;
        fn scale(x: f32, y: f32, z: f32) -> Matrix;
        fn diagonal(r: f32, g: f32, b: f32, a: f32) -> Matrix;
        fn cover_transform(x: f32, y: f32, z: f32, angle: f32) -> Matrix;
        fn star_transform(x: f32, y: f32, angle: f32) -> Matrix;
        fn hue_rotation(angle: f32) -> Matrix;
        fn premultiply(self: &mut LyricColors);
        fn transforms() -> Transforms;
        fn dance_note(kind: i32, glow: f32, time: f64, scale: f32, x: f32, y: f32) -> DanceNote;
        fn report_marker(marker: Marker, error: u32);
        fn report_step(operation: &str, action: Diagnostic, label: &str, error: u32);
        fn configured_background(settings: &Registry) -> Result<Matrix>;
        fn background(separation: f32) -> Matrix;
        fn stereo_depth() -> f32;
    }
}

pub fn place(monitors: &[Rect], requested: Rect) -> Result<Placement, &'static str> {
    let mut displays = monitors.iter().filter(|r| r.width > 0 && r.height > 0);
    let first = displays.next().ok_or("No usable display bounds")?;
    let mut left = i64::from(first.x);
    let mut top = i64::from(first.y);
    let mut right = left + i64::from(first.width);
    let mut bottom = top + i64::from(first.height);
    for r in displays {
        left = left.min(i64::from(r.x));
        top = top.min(i64::from(r.y));
        right = right.max(i64::from(r.x) + i64::from(r.width));
        bottom = bottom.max(i64::from(r.y) + i64::from(r.height));
    }
    let contains = |x, y| (left..right).contains(&x) && (top..bottom).contains(&y);
    let (w, h) = (right - left, bottom - top);
    let (mut x, mut y) = (i64::from(requested.x), i64::from(requested.y));
    let (mut width, mut height) = (i64::from(requested.width), i64::from(requested.height));
    let moved = !contains(x, y);
    // Keep the original desktop-extent comparisons, including on monitors
    // left of the primary display. The origin adjustment precedes resizing.
    if moved {
        if x < left {
            x = left;
        } else if x > w {
            x = w - width;
        }
        if y < top {
            y = top;
        } else if y > h {
            y = h - height;
        }
    }
    let coord = |n: i64| i32::try_from(n).map_err(|_| "Window coordinates out of range");
    let (origin_x, origin_y) = (coord(x)?, coord(y)?);
    let resized = !contains(x + width, y + height);
    if resized {
        if x + width > w {
            width = w;
            x = 0;
        }
        if y + height > h {
            height = h;
            y = top - height;
        }
    }
    let window = Rect {
        x: coord(x)?,
        y: coord(y)?,
        width: coord(width)?,
        height: coord(height)?,
    };
    Ok(Placement {
        window,
        moved,
        resized,
        origin_x,
        origin_y,
    })
}

pub fn drawable(width: i32, height: i32) -> Extent {
    // A minimized window may report zero drawable pixels. Keep the
    // projection and aspect ratio finite until a valid resize arrives.
    let mut width = width.max(1) as f32;
    let mut height = height.max(1) as f32;
    if height < 0.56 * width {
        width = (height / 0.56).round();
    }
    if height > 0.8 * width {
        height = (0.8 * width).round();
    }
    Extent { width, height }
}

pub fn viewports(width: i32, height: i32, canvas: Extent, split: bool) -> Viewports {
    if !split {
        return Viewports {
            canvas,
            eye: canvas,
            x: 0.5 * (width as f32 - canvas.width),
            y: 0.5 * (height as f32 - canvas.height),
        };
    }
    // HDMI frame packing leaves a gap between the eyes.
    let (canvas, eye, y) = match (width, height) {
        (1280, 1470) | (1920, 2205) => {
            let eye = Extent {
                width: width as f32,
                height: if width == 1280 { 720.0 } else { 1080.0 },
            };
            (eye, eye, height as f32 - eye.height)
        }
        _ => {
            let eye = Extent {
                width: canvas.width,
                height: canvas.height * 0.5,
            };
            (canvas, eye, eye.height)
        }
    };
    Viewports {
        canvas,
        eye,
        x: 0.0,
        y,
    }
}

pub fn stereo(
    requested: bool,
    supported: bool,
    mode: u32,
    fullscreen: bool,
    warned: &mut bool,
) -> Stereo {
    if !requested {
        *warned = false;
    }
    let warn = requested && !supported && !*warned;
    *warned |= warn;
    let over_under = mode == 2;
    let enabled = requested && supported && (!over_under || fullscreen);
    Stereo {
        enabled,
        warn,
        composite: enabled && !over_under,
    }
}

pub fn channels(mode: u32, right: bool) -> Matrix {
    let color = 2.0f32 / 3.0;
    let gray = 0.5 * (1.0 - color);
    let mut matrix = Matrix::default();
    for row in 0..3 {
        let active = match mode {
            0 => (row == 0) != right, // Red/cyan
            1 => (row == 1) != right, // Green/magenta
            _ => false,
        };
        if active {
            for column in 0..3 {
                matrix.values[4 * column + row] = if column == row { color } else { gray };
            }
        }
    }
    matrix.values[15] = 1.0;
    matrix
}

const NEAR: f32 = 0.1;
const FAR: f32 = 110.0;
const Z0: f32 = 1.5;

pub fn stereo_depth() -> f32 {
    Z0 - 2.0 * NEAR
}

pub fn separation(enabled: bool, percent: f32) -> f32 {
    if enabled { 0.001 * percent } else { 0.0 }
}

pub fn background(separation: f32) -> Matrix {
    let z = FAR - 0.1;
    let scale = (z / Z0) * (1.0 + 2.0 * separation);
    let mut matrix = Matrix::default();
    for i in [0, 5, 10] {
        matrix.values[i] = scale;
    }
    matrix.values[14] = -z + Z0;
    matrix.values[15] = 1.0;
    matrix
}

pub fn projection(height: f32, x: f32, y: f32, fraction: f32) -> Matrix {
    let (px, py) = (fraction * x, fraction * y);
    let f = NEAR / Z0;
    let (left, right) = (f * (-0.5 - px), f * (0.5 - px));
    let (bottom, top) = (f * (0.5 * height - py), f * (-0.5 * height - py));
    let mut matrix = Matrix::default();
    let m = &mut matrix.values;
    m[0] = 2.0 * NEAR / (right - left);
    m[5] = 2.0 * NEAR / (top - bottom);
    m[8] = (right + left) / (right - left);
    m[9] = (top + bottom) / (top - bottom);
    m[10] = -(FAR + NEAR) / (FAR - NEAR);
    m[11] = -1.0;
    m[14] = -(2.0 * FAR * NEAR) / (FAR - NEAR);
    // Keep zero terms in the eye-space product, including for centered views.
    matrix.product(&translation(x - px, y - py, -Z0))
}
