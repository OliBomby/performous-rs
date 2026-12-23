//! Shader stages in compilation order, theme source expansion and driver logs.
mod driver;
mod program;
use crate::assets::read_file;
pub use program::Programs;

use std::io;

pub mod types {
    pub(crate) use crate::display::types::Uniforms;
    #[derive(Debug, Default)]
    pub struct Handles {
        pub color: u32,
        pub texture: u32,
        pub object: u32,
        pub dance: u32,
        pub blocks: Uniforms,
    }

    pub use super::{Binding, Source, Stage};
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Stage {
    Geometry,
    Vertex,
    Fragment,
}

#[derive(Debug, Copy, Clone)]
pub struct Source {
    pub program: &'static str,
    pub file: &'static str,
    pub defines: &'static str,
    pub stage: Stage,
}

// Per window. Replacing the handles invalidates every pending restore.
#[derive(Debug, Default)]
pub struct Binding {
    pub(crate) handles: types::Handles,
    pub(crate) blend: crate::textures::types::BlendState,
    pub(crate) active: u32,
    generation: u32,
}

const TEXTURE: &str = "#define ENABLE_TEXTURING\n#define ENABLE_VERTEX_COLOR\n";
const PROGRAMS: [(&str, &str, &str); 4] = [
    (
        "color",
        "shaders/core.vert",
        "#define ENABLE_VERTEX_COLOR\n",
    ),
    ("texture", "shaders/core.vert", TEXTURE),
    ("3dobject", "shaders/core.vert", "#define ENABLE_LIGHTING\n"),
    ("dancenote", "shaders/dancenote.vert", TEXTURE),
];

// The driver compiles all geometry stages before applying program defines.
fn source_plan(stereo: bool) -> impl Iterator<Item = Source> {
    let geometry = PROGRAMS
        .into_iter()
        .take(if stereo { PROGRAMS.len() } else { 0 });
    geometry
        .map(|(program, _, _)| Source {
            program,
            file: "shaders/stereo3d.geom",
            defines: "",
            stage: Stage::Geometry,
        })
        .chain(PROGRAMS.into_iter().flat_map(|(program, vertex, defines)| {
            [
                Source {
                    program,
                    file: vertex,
                    defines,
                    stage: Stage::Vertex,
                },
                Source {
                    program,
                    file: "shaders/core.frag",
                    defines,
                    stage: Stage::Fragment,
                },
            ]
        }))
}

pub fn sources(stereo: bool) -> Vec<Source> {
    source_plan(stereo).collect()
}

impl Source {
    /// Pass a NUL-terminated buffer to glShaderSource, preserving non-UTF-8
    /// bytes in comments. As in the original loader, only the first marker changes.
    pub fn read(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        let mut bytes = read_file(path)?;
        if let Some(end) = bytes.iter().position(|&b| b == 0) {
            bytes.truncate(end);
        }
        const MARKER: &[u8] = b"//DEFINES";
        bytes
            .try_reserve(self.defines.len() + 1)
            .map_err(io::Error::other)?;
        if !self.defines.is_empty()
            && let Some(start) = bytes.windows(MARKER.len()).position(|w| w == MARKER)
        {
            bytes.splice(start..start + MARKER.len(), self.defines.bytes());
        }
        bytes.push(0);
        Ok(bytes)
    }
}

pub fn diagnostic(program: &str, text: &[u8], indent: &str) -> String {
    // Older Radeon drivers report a prefix of this message on successful links.
    const SUCCESS: &[u8] =
        b"Vertex shader(s) linked, fragment shader(s) linked, geometry shader(s) linked.";
    if SUCCESS.starts_with(text) {
        return String::new();
    }
    let text = String::from_utf8_lossy(text);
    let mut message = format!("Shader={program}: ");
    for (index, line) in text.split_inclusive('\n').enumerate() {
        if index > 0 {
            message.push_str(indent);
        }
        message.push_str(line);
    }
    message
}

pub(crate) struct Change {
    pub(crate) previous: u32,
    pub(crate) generation: u32,
    pub(crate) changed: bool,
}

#[derive(Copy, Clone)]
pub(crate) enum Program {
    Color,
    Texture,
    Object,
    Dance,
}

impl Program {
    pub(crate) fn id(self, handles: &types::Handles) -> u32 {
        match self {
            Self::Color => handles.color,
            Self::Texture => handles.texture,
            Self::Object => handles.object,
            Self::Dance => handles.dance,
        }
    }
}

impl Binding {
    pub(crate) fn reset(&mut self) {
        self.handles = types::Handles::default();
        self.blend = Default::default();
        self.initialized(0);
    }

    pub(crate) fn prepare(&mut self, view: &mut crate::display::types::DrawView, program: Program) {
        view.program = program.id(&self.handles);
        view.bind = self.select(view.program).changed;
        view.set_blend = self.blend.blend(crate::textures::types::Blend::Alpha);
        view.factors = self.blend;
    }

    // Program IDs can be reused by GL on a shader rebuild. A guard for
    // an older build must never reactivate that build's deleted program.
    fn initialized(&mut self, program: u32) {
        self.generation = self.generation.wrapping_add(1);
        self.active = program;
    }

    pub(crate) fn select(&mut self, program: u32) -> Change {
        let previous = std::mem::replace(&mut self.active, program);
        Change {
            previous,
            generation: self.generation,
            changed: previous != program,
        }
    }

    pub(crate) fn restore(&mut self, saved: &Change) -> bool {
        saved.generation == self.generation && self.select(saved.previous).changed
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Program,
        types::{Binding, Handles},
    };

    #[test]
    fn draw_programs_select_their_own_handles_and_restore_after_nested_draws() {
        let handles = Handles {
            color: 2,
            texture: 3,
            object: 5,
            dance: 7,
            ..Default::default()
        };
        let mut gl = Binding::default();
        gl.initialized(3);
        let texture = gl.select(Program::Texture.id(&handles));
        assert!(!texture.changed);
        let dance = gl.select(Program::Dance.id(&handles));
        assert_eq!(gl.active, 7);
        let object = gl.select(Program::Object.id(&handles));
        assert_eq!(gl.active, 5);
        let solid = gl.select(Program::Color.id(&handles));
        assert_eq!(gl.active, 2);
        assert!(gl.restore(&solid));
        assert_eq!(gl.active, 5);
        assert!(gl.restore(&object));
        assert_eq!(gl.active, 7);
        assert!(gl.restore(&dance));
        assert_eq!(gl.active, 3);
    }

    #[test]
    fn views_restore_alpha_after_glyphs_stereo_and_shader_resets() {
        use crate::textures::types::Blend;
        let mut gl = Binding::default();
        let mut view = crate::display::types::DrawView::default();
        for previous in [Blend::Empty, Blend::Premultiplied, Blend::Additive] {
            gl.blend.blend(previous);
            gl.prepare(&mut view, Program::Color);
            assert!(view.set_blend);
            assert_eq!(
                (view.factors.source, view.factors.destination),
                (0x302, 0x303)
            );
            gl.prepare(&mut view, Program::Texture);
            assert!(!view.set_blend);
        }
        gl.reset();
        gl.prepare(&mut view, Program::Color);
        assert!(view.set_blend);
    }

    #[test]
    fn resetting_shaders_forgets_ids_even_when_the_rebuild_fails() {
        let mut gl = Binding::default();
        gl.initialized(4);
        let saved = gl.select(7);
        gl.handles.color = 4;
        gl.handles.texture = 7;
        gl.reset();
        assert_eq!(gl.handles.color, 0);
        assert_eq!(gl.handles.texture, 0);
        assert_eq!(gl.active, 0);
        assert!(!gl.restore(&saved));

        gl.handles.color = 4;
        gl.handles.texture = 7;
        let mut view = crate::display::types::DrawView::default();
        gl.prepare(&mut view, Program::Color);
        assert_eq!(view.program, 4);
        assert!(view.bind);
        gl.prepare(&mut view, Program::Color);
        assert!(!view.bind);
        gl.prepare(&mut view, Program::Texture);
        assert!(view.bind);
        assert_eq!(view.program, 7);
    }

    #[test]
    fn nested_programs_restore_the_background_without_rebinding_repeated_textures() {
        let mut gl = Binding::default();
        gl.initialized(4);
        assert!(gl.select(7).changed);
        let quad = gl.select(7);
        assert!(!quad.changed);
        let color = gl.select(4);
        let object = gl.select(10);
        assert!(gl.restore(&object));
        assert_eq!(gl.active, 4);
        assert!(gl.restore(&color));
        assert!(!gl.restore(&quad));
        assert_eq!(gl.active, 7);
    }

    #[test]
    fn shader_rebuild_invalidates_pending_restores_even_when_ids_are_reused() {
        let mut gl = Binding::default();
        gl.initialized(2);
        let previous = gl.select(3);
        gl.initialized(3);
        assert!(!gl.restore(&previous));
        assert_eq!(gl.active, 3);
    }
}
