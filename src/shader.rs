//! Shader stages in compilation order, theme source expansion and driver logs.
mod program;
use crate::assets::read_file;
use ffi::{Source, Stage};
pub use program::{Programs, programs};
use std::io;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "shaders")]
pub mod ffi {
    #[derive(Debug, PartialEq, Eq)]
    enum Stage {
        Geometry,
        Vertex,
        Fragment,
    }
    struct Source {
        program: String,
        file: String,
        defines: String,
        stage: Stage,
    }
    #[derive(Debug, Default)]
    struct Handles {
        color: u32,
        texture: u32,
        object: u32,
        dance: u32,
        blocks: Uniforms,
    }

    extern "C++" {
        include!("performous-core/src/textures.rs.h");
        #[namespace = "textures"]
        type BlendState = crate::textures::ffi::BlendState;
    }

    // Per window. Replacing the handles invalidates every pending restore.
    #[derive(Debug, Default)]
    struct Binding {
        handles: Handles,
        blend: BlendState,
        active: u32,
        generation: u32,
    }
    struct Buffers {
        array: u32,
        vertices: u32,
        uniforms: u32,
    }

    // SAFETY: the renderer owns this driver and uses it on the GL thread.
    // Uploads copy bytes before returning. Driver calls retain no borrows.
    unsafe extern "C++" {
        include!("shaderhost.hh");
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type Uniforms = crate::display::ffi::Uniforms;
        #[namespace = "display"]
        type VertexLayout = crate::display::ffi::VertexLayout;
        type Driver;
        fn uniform_alignment(self: &Driver) -> u32;
        fn create_buffers(self: &Driver, layout: &VertexLayout, bytes: usize) -> Result<Buffers>;
        fn delete_buffers(self: &Driver, buffers: &Buffers);
        include!("performous-core/src/assets.rs.h");
        #[namespace = "assets"]
        type Installation = crate::assets::Installation;
        fn error(self: &Driver) -> u32;
        fn new_stage(self: &Driver, kind: u32) -> u32;
        fn upload(self: &Driver, id: u32, bytes: &[u8]) -> Result<()>;
        fn compile(self: &Driver, id: u32);
        fn compiled(self: &Driver, id: u32) -> bool;
        fn new_program(self: &Driver) -> u32;
        fn attach(self: &Driver, program: u32, stage: u32);
        fn link(self: &Driver, program: u32);
        fn detach(self: &Driver, program: u32, stage: u32);
        fn linked(self: &Driver, id: u32) -> bool;
        fn info_size(self: &Driver, id: u32, stage: bool) -> i32;
        fn read_info(self: &Driver, id: u32, stage: bool, bytes: &mut [u8]) -> i32;
        fn activate(self: &Driver, program: u32);
        fn bind_uniforms(self: &Driver, buffer: u32);
        fn block_index(self: &Driver, program: u32, name: &str) -> Result<u32>;
        fn bind_range(self: &Driver, buffer: u32, slot: u32, offset: usize, size: usize);
        fn bind_block(self: &Driver, program: u32, index: u32, slot: u32);
        fn location(self: &Driver, program: u32, name: &str) -> Result<i32>;
        fn delete_stage(self: &Driver, id: u32);
        fn delete_program(self: &Driver, id: u32);
    }

    extern "Rust" {
        type Programs;
        fn programs(driver: UniquePtr<Driver>) -> Result<Box<Programs>>;
        fn build(
            self: &mut Programs,
            stereo: bool,
            assets: &Installation,
            theme: &str,
        ) -> Result<Handles>;
        fn reset(self: &mut Programs);
        fn uniform(self: &mut Programs, program: &str, name: &str) -> Result<i32>;
    }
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

pub fn sources(stereo: bool) -> Vec<Source> {
    let mut list = Vec::with_capacity(if stereo { 12 } else { 8 });
    if stereo {
        // Geometry is compiled for all programs before any program defines are set.
        for (program, _, _) in PROGRAMS {
            list.push(Source {
                program: program.into(),
                file: "shaders/stereo3d.geom".into(),
                defines: String::new(),
                stage: Stage::Geometry,
            });
        }
    }
    for (program, vertex, defines) in PROGRAMS {
        for (file, stage) in [
            (vertex, Stage::Vertex),
            ("shaders/core.frag", Stage::Fragment),
        ] {
            list.push(Source {
                program: program.into(),
                file: file.into(),
                defines: defines.into(),
                stage,
            });
        }
    }
    list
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
    pub(crate) fn id(self, handles: &ffi::Handles) -> u32 {
        match self {
            Self::Color => handles.color,
            Self::Texture => handles.texture,
            Self::Object => handles.object,
            Self::Dance => handles.dance,
        }
    }
}

impl ffi::Binding {
    pub(crate) fn reset(&mut self) {
        self.handles = ffi::Handles::default();
        self.blend = Default::default();
        self.initialized(0);
    }

    #[cfg(any(feature = "desktop-sdl", test))]
    pub(crate) fn prepare(&mut self, view: &mut crate::display::ffi::DrawView, program: Program) {
        view.program = program.id(&self.handles);
        view.bind = self.select(view.program).changed;
        view.set_blend = self.blend.blend(crate::textures::ffi::Blend::Alpha);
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
        ffi::{Binding, Handles},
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
        use crate::textures::ffi::Blend;
        let mut gl = Binding::default();
        let mut view = crate::display::ffi::DrawView::default();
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
        let mut view = crate::display::ffi::DrawView::default();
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
