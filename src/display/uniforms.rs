//! Uniform blocks use the shader's column-major order and std140 sizes.
//! The driver may require additional alignment *between* blocks.
use super::ffi::ViewErrors;
use super::ffi::{DanceNote, LyricColors, Matrices, StereoParams, Uniforms};
use crate::textures::ffi::Vertex;
use std::cell::RefCell;
use std::mem::{offset_of, size_of};

pub struct Attribute {
    pub components: i32,
    pub offset: usize,
}

pub struct VertexLayout {
    pub stride: i32,
    pub attributes: [Attribute; 4],
}

// Array indices are the explicit attribute locations in the vertex shaders.
pub fn vertex_layout() -> VertexLayout {
    let v = Vertex::default();
    let field = |width: usize, offset| Attribute {
        components: width as i32,
        offset,
    };
    VertexLayout {
        stride: size_of::<Vertex>() as i32,
        attributes: [
            field(v.position.len(), offset_of!(Vertex, position)),
            field(v.uv.len(), offset_of!(Vertex, uv)),
            field(v.normal.len(), offset_of!(Vertex, normal)),
            field(v.color.len(), offset_of!(Vertex, color)),
        ],
    }
}

pub fn uniforms(alignment: u32) -> Uniforms {
    let alignment = alignment.max(1) as usize;
    let align = |end: usize| end.div_ceil(alignment) * alignment;
    let stereo = align(size_of::<Matrices>());
    let lyrics = align(stereo + size_of::<StereoParams>());
    let dance = align(lyrics + size_of::<LyricColors>());
    Uniforms {
        color: offset_of!(Matrices, color),
        stereo,
        lyrics,
        dance,
        size: dance + size_of::<DanceNote>(),
    }
}

impl LyricColors {
    pub fn premultiply(&mut self) {
        for color in [
            &mut self.fill,
            &mut self.stroke,
            &mut self.new_fill,
            &mut self.new_stroke,
        ] {
            let [r, g, b, a] = *color;
            *color = [a * r, a * g, a * b, a];
        }
    }
}

/// No texel can match the negative sentinel used by core.frag.
pub fn no_highlight() -> LyricColors {
    LyricColors {
        fill: [-1.; 4],
        stroke: [-1.; 4],
        new_fill: [-1.; 4],
        new_stroke: [-1.; 4],
    }
}

#[cfg(any(feature = "desktop-sdl", test))]
impl StereoParams {
    pub(super) fn bits(&self) -> [u32; 4] {
        let [a, b] = self.padding;
        [self.separation, self.depth, a, b].map(f32::to_bits)
    }
}

pub fn stereo_params(separation: f32) -> StereoParams {
    StereoParams {
        separation,
        depth: super::stereo_depth(),
        padding: [7., 13.],
    }
}

pub fn dance_note(kind: i32, glow: f32, time: f64, scale: f32, x: f32, y: f32) -> DanceNote {
    DanceNote {
        kind,
        glow,
        clock: time as f32,
        scale,
        position: [x, y],
        padding: [7., 13.],
    }
}

// All nested driver operations have fixed names. Keep just the pointers
// in the per-thread stack and format the call chain only on errors.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Diagnostic {
    Enter,
    Checkpoint,
    Leave,
}

#[derive(Default)]
struct Trace {
    levels: Vec<(&'static str, &'static str)>,
}

impl Trace {
    fn advance(&mut self, action: Diagnostic, label: &'static str) {
        match action {
            Diagnostic::Enter => self.levels.push((label, "")),
            Diagnostic::Leave => {
                self.levels.pop();
            }
            Diagnostic::Checkpoint => {
                if let Some(current) = self.levels.last_mut() {
                    current.1 = label;
                }
            }
        }
    }

    fn check(&mut self, action: Diagnostic, label: &'static str, error: u32) -> String {
        // Report against the stack as it was before the operation.
        let message = if error == 0 {
            String::new()
        } else if action == Diagnostic::Enter {
            self.step(label, action, label, error)
        } else if let Some((current, parents)) = self.levels.split_last() {
            error_message(parents, current.0, action, label, error)
        } else {
            String::new()
        };
        self.advance(action, label);
        message
    }

    fn step(&self, operation: &str, action: Diagnostic, label: &str, error: u32) -> String {
        error_message(&self.levels, operation, action, label, error)
    }
}

impl ViewErrors {
    // A view has no callbacks into scene drawing. Only replay its nested
    // diagnostic scopes when the driver actually reported an error.
    #[cfg(feature = "desktop-sdl")]
    pub(crate) fn report(self) {
        if self != Self::default() {
            TRACE.with_borrow_mut(|trace| self.dispatch(trace, log_error));
        }
    }

    #[cfg(any(feature = "desktop-sdl", test))]
    fn dispatch(self, trace: &mut Trace, mut log: impl FnMut(String)) {
        use Diagnostic as D;
        for (stage, label, error) in [
            (D::Enter, "Window::view", self.entry),
            (D::Checkpoint, "setup", self.setup),
            (D::Enter, "Shader::bind", self.bind),
            (D::Leave, "", self.bound),
            (D::Leave, "", self.finish),
        ] {
            let message = trace.check(stage, label, error);
            if !message.is_empty() {
                log(message);
            }
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum Marker {
    Quad,
    Texture,
    Guitar,
    Bound,
    Wrap,
    End,
}

impl Marker {
    fn label(self) -> (Diagnostic, &'static str) {
        match self {
            Self::Quad => (Diagnostic::Enter, "OpenGLTexture::draw()"),
            Self::Texture => (Diagnostic::Enter, "UseTexture"),
            Self::Guitar => (Diagnostic::Enter, "GuitarGraph::draw"),
            Self::Bound => (Diagnostic::Checkpoint, "texture"),
            Self::Wrap => (Diagnostic::Checkpoint, "repeat mode"),
            Self::End => (Diagnostic::Leave, ""),
        }
    }
}

fn error_message(
    parents: &[(&str, &str)],
    operation: &str,
    action: Diagnostic,
    label: &str,
    error: u32,
) -> String {
    let mut message = String::new();
    if error != 0 {
        for (name, stage) in parents {
            message.push_str(name);
            if !stage.is_empty() {
                message.push_str(" after ");
                message.push_str(stage);
            }
            message.push_str(": ");
        }
        message.push_str(operation);
        message.push(' ');
        message.push_str(match action {
            Diagnostic::Enter => "before starting",
            Diagnostic::Leave => "after finishing",
            Diagnostic::Checkpoint => label,
        });
        message.push_str(": ");
        message.push_str(match error {
            0x0500 => "Invalid enum",
            0x0501 => "Invalid value",
            0x0502 => "Invalid operation",
            0x0503 => "Stack overflow",
            0x0504 => "Stack underflow",
            0x0505 => "Out of memory",
            0x0506 => "FBO is not complete",
            _ => "Unknown error",
        });
    }
    message
}

thread_local! {
    static TRACE: RefCell<Trace> = const { RefCell::new(Trace { levels: Vec::new() }) };
}

pub fn diagnostic(action: Diagnostic, label: &'static str, error: u32) -> String {
    TRACE.with_borrow_mut(|trace| trace.check(action, label, error))
}

#[inline]
pub(crate) fn report_marker(marker: Marker, error: u32) {
    let (action, label) = marker.label();
    if error == 0 {
        TRACE.with_borrow_mut(|trace| trace.advance(action, label));
    } else {
        report_gl(action, label, error);
    }
}

pub fn report_gl(action: Diagnostic, label: &'static str, error: u32) {
    log_error(diagnostic(action, label, error));
}

pub(crate) fn report_step(operation: &str, action: Diagnostic, label: &str, error: u32) {
    if error != 0 {
        log_error(TRACE.with_borrow(|trace| trace.step(operation, action, label, error)));
    }
}

// Direct driver operations contain no nested draws. Preserve the outer
// label throughout and only consult the trace when an error occurred.
#[inline]
pub(crate) fn report_operation(
    operation: &'static str,
    entry: u32,
    checkpoints: &[(&'static str, u32)],
    finish: u32,
) {
    report_step(operation, Diagnostic::Enter, "", entry);
    for &(label, error) in checkpoints {
        report_step(operation, Diagnostic::Checkpoint, label, error);
    }
    report_step(operation, Diagnostic::Leave, "", finish);
}

fn log_error(message: String) {
    use crate::logging::{
        ffi::{Level, System},
        record,
    };
    if !message.is_empty() {
        record(System::OPENGL, Level::Error, message.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Diagnostic as D;

    #[test]
    fn interleaved_vertices_match_the_four_shader_inputs() {
        let layout = vertex_layout();
        assert_eq!(layout.stride, 48);
        assert_eq!(
            layout
                .attributes
                .map(|field| (field.components, field.offset)),
            [(3, 0), (2, 12), (3, 20), (4, 32)]
        );
    }

    #[test]
    fn lyrics_premultiply_each_color_and_clear_with_the_negative_sentinel() {
        let mut colors = LyricColors {
            fill: [1., 1., 1., 0.5],
            stroke: [1., 0., 0., 0.25],
            new_fill: [1., 0.25, 0.5, 0.5],
            new_stroke: [1., 1., 1., 0.],
        };
        colors.premultiply();
        assert_eq!(colors.fill, [0.5; 4]);
        assert_eq!(colors.stroke, [0.25, 0., 0., 0.25]);
        assert_eq!(colors.new_fill, [0.5, 0.125, 0.25, 0.5]);
        assert_eq!(colors.new_stroke, [0.; 4]);
        let off = no_highlight();
        for channel in [off.fill, off.stroke, off.new_fill, off.new_stroke] {
            assert_eq!(channel, [-1.; 4]);
        }
    }

    #[test]
    fn block_layout_includes_driver_gaps_and_internal_padding() {
        let small = uniforms(16);
        assert_eq!(
            (
                small.color,
                small.stereo,
                small.lyrics,
                small.dance,
                small.size
            ),
            (192, 256, 272, 336, 368)
        );
        let large = uniforms(256);
        assert_eq!(
            (large.stereo, large.lyrics, large.dance, large.size),
            (256, 512, 768, 800)
        );
        let note = dance_note(4, 0.3, 1.25, 2., -0.1, 0.4);
        assert_eq!(note.position, [-0.1, 0.4]);
        assert_eq!(note.clock, 1.25);
        assert_eq!(note.padding, stereo_params(0.5).padding);
    }

    #[test]
    fn quad_markers_preserve_nested_shader_and_wrapping_diagnostics() {
        let mut trace = Trace::default();
        for marker in [
            Marker::Guitar,
            Marker::Quad,
            Marker::Texture,
            Marker::End,
            Marker::Bound,
            Marker::Wrap,
        ] {
            let (action, name) = marker.label();
            assert!(trace.check(action, name, 0).is_empty());
            if marker == Marker::Texture {
                assert_eq!(
                    trace.step("Shader::bind", D::Enter, "", 0x0500),
                    "GuitarGraph::draw: OpenGLTexture::draw(): UseTexture: Shader::bind before starting: Invalid enum"
                );
            }
        }
        assert_eq!(
            trace.step("VertexArray::draw", D::Checkpoint, "draw arrays", 0x0502),
            "GuitarGraph::draw: OpenGLTexture::draw() after repeat mode: VertexArray::draw draw arrays: Invalid operation"
        );
    }

    #[test]
    fn stereo_updates_compare_the_entire_shader_block_by_bits() {
        let original = stereo_params(0.).bits();
        assert_ne!(original, stereo_params(-0.).bits());
        let mut next = stereo_params(0.);
        next.depth += 1.;
        assert_ne!(original, next.bits());
        next = stereo_params(f32::from_bits(0x7fc00003));
        assert_eq!(
            next.bits(),
            stereo_params(f32::from_bits(0x7fc00003)).bits()
        );
        next.padding[1] = -1.;
        assert_ne!(
            next.bits(),
            stereo_params(f32::from_bits(0x7fc00003)).bits()
        );
    }

    #[test]
    fn view_errors_keep_shader_order_and_restore_the_outer_draw() {
        let mut trace = Trace::default();
        trace.check(D::Enter, "Window::render", 0);
        trace.check(D::Checkpoint, "FBO", 0);
        let mut messages = Vec::new();
        ViewErrors::default().dispatch(&mut trace, |s| messages.push(s));
        assert!(messages.is_empty());
        ViewErrors {
            entry: 0x0500,
            setup: 0x0501,
            bind: 0x0502,
            bound: 0x0505,
            finish: 0x0506,
        }
        .dispatch(&mut trace, |s| messages.push(s));
        assert_eq!(
            messages,
            [
                "Window::render after FBO: Window::view before starting: Invalid enum",
                "Window::render after FBO: Window::view setup: Invalid value",
                "Window::render after FBO: Window::view after setup: Shader::bind before starting: Invalid operation",
                "Window::render after FBO: Window::view after setup: Shader::bind after finishing: Out of memory",
                "Window::render after FBO: Window::view after finishing: FBO is not complete",
            ]
        );
        assert_eq!(trace.levels, [("Window::render", "FBO")]);
    }

    #[test]
    fn direct_checks_match_nested_diagnostics_without_changing_parent_state() {
        let mut trace = Trace::default();
        trace.check(D::Enter, "Texture", 0);
        trace.check(D::Checkpoint, "repeat mode", 0);
        for (stage, point) in [
            (D::Enter, ""),
            (D::Checkpoint, "draw arrays"),
            (D::Leave, ""),
        ] {
            let direct = trace.step("VertexArray::draw", stage, point, 0x0502);
            let start = trace.check(D::Enter, "VertexArray::draw", 0x0502);
            let inside = trace.check(D::Checkpoint, "draw arrays", 0x0502);
            let end = trace.check(D::Leave, "", 0x0502);
            let expected = match stage {
                D::Enter => start,
                D::Leave => end,
                D::Checkpoint => inside,
            };
            assert_eq!(direct, expected);
        }
        assert_eq!(
            trace.check(D::Leave, "", 0x0500),
            "Texture after finishing: Invalid enum"
        );
    }

    #[test]
    fn nested_errors_show_the_last_checkpoint_of_each_outer_draw() {
        assert_eq!(
            diagnostic(D::Enter, "Window", 0x0500),
            "Window before starting: Invalid enum"
        );
        assert!(diagnostic(D::Checkpoint, "setup", 0).is_empty());
        assert!(diagnostic(D::Enter, "Texture", 0).is_empty());
        assert_eq!(
            diagnostic(D::Checkpoint, "bind", 0x0506),
            "Window after setup: Texture bind: FBO is not complete"
        );
        assert_eq!(
            diagnostic(D::Enter, "Quad", 0x0501),
            "Window after setup: Texture after bind: Quad before starting: Invalid value"
        );
        assert!(diagnostic(D::Leave, "", 0).is_empty());
        assert_eq!(
            diagnostic(D::Leave, "", 0x0502),
            "Window after setup: Texture after finishing: Invalid operation"
        );
        assert_eq!(
            diagnostic(D::Leave, "", 1),
            "Window after finishing: Unknown error"
        );
    }
}
