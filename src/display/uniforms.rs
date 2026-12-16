//! Uniform blocks use the shader's column-major order and std140 sizes.
//! The driver may require additional alignment *between* blocks.
use super::ffi::{Attribute, VertexLayout};
use super::ffi::{DanceNote, Diagnostic, LyricColors, Matrices, StereoParams, Uniforms};
use crate::textures::ffi::Vertex;
use std::cell::RefCell;
use std::mem::{offset_of, size_of};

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

// Keep storage at the deepest nesting reached. The usual error-free path
// updates only the current level and does not format the entire call chain.
#[derive(Default)]
struct Trace {
    levels: Vec<(String, String)>,
    depth: usize,
}

impl Trace {
    fn check(&mut self, action: Diagnostic, label: &str, error: u32) -> String {
        if action == Diagnostic::Enter {
            if self.depth == self.levels.len() {
                self.levels.push(Default::default());
            }
            let (name, stage) = &mut self.levels[self.depth];
            label.clone_into(name);
            stage.clear();
            self.depth += 1;
        }
        let Some((current, parents)) = self.levels[..self.depth].split_last_mut() else {
            return String::new();
        };
        let message = error_message(parents, &current.0, action, label, error);
        match action {
            Diagnostic::Leave => self.depth -= 1,
            Diagnostic::Checkpoint => label.clone_into(&mut current.1),
            _ => {}
        }
        message
    }

    // A native call with no nested draws only needs the surrounding
    // stack on failure. Never push a transient level on the common path.
    fn step(&self, operation: &str, action: Diagnostic, label: &str, error: u32) -> String {
        error_message(&self.levels[..self.depth], operation, action, label, error)
    }
}

fn error_message(
    parents: &[(String, String)],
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
            _ => label,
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
    static TRACE: RefCell<Trace> = RefCell::default();
}

pub fn diagnostic(action: Diagnostic, label: &str, error: u32) -> String {
    TRACE.with_borrow_mut(|trace| trace.check(action, label, error))
}

pub fn report_gl(action: Diagnostic, label: &str, error: u32) {
    log_error(diagnostic(action, label, error));
}

pub(super) fn report_step(operation: &str, action: Diagnostic, label: &str, error: u32) {
    log_error(TRACE.with_borrow(|trace| trace.step(operation, action, label, error)));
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
                _ => inside,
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
