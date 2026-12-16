//! GL object ownership is confined to the thread with the current context.
//! Reserve a place for each stage before creating it, including on an error path.
use super::{
    diagnostic,
    ffi::{Buffers, Driver, Handles, Source, Stage, Uniforms},
    source_plan,
};
use crate::{
    assets::Installation,
    display::{
        self,
        ffi::{DanceNote, Diagnostic, LyricColors, Matrices, StereoParams},
    },
    logging::{
        ffi::{Level, System},
        record,
    },
};
use std::{borrow::Cow, collections::BTreeMap};

pub struct Programs {
    driver: cxx::UniquePtr<Driver>,
    buffers: Option<(Buffers, Uniforms)>,
    entries: BTreeMap<Cow<'static, str>, Program>,
}

#[derive(Default)]
struct Program {
    id: u32,
    stages: Vec<u32>,
    uniforms: BTreeMap<String, i32>,
}

pub fn programs(driver: cxx::UniquePtr<Driver>) -> Result<Box<Programs>, &'static str> {
    if driver.is_null() {
        return Err("Missing OpenGL driver.");
    }
    Ok(Box::new(Programs {
        driver,
        buffers: None,
        entries: BTreeMap::new(),
    }))
}

fn error(message: String) {
    if !message.is_empty() {
        record(System::OPENGL, Level::Error, message.as_bytes());
    }
}

// Compilation and linking already know the GL object kind, so neither
// log operation needs to ask the driver to identify the handle again.
enum Object {
    Stage(u32),
    Program(u32),
}

struct Check<'a>(&'a Driver);
impl<'a> Check<'a> {
    fn enter(driver: &'a Driver, label: &'static str) -> Self {
        display::report_gl(Diagnostic::Enter, label, driver.error());
        Self(driver)
    }
    fn at(&self, label: &'static str) {
        display::report_gl(Diagnostic::Checkpoint, label, self.0.error());
    }
    fn report(&self, name: &str, object: Object) -> Result<(), String> {
        let (id, stage) = match object {
            Object::Stage(id) => (id, true),
            Object::Program(id) => (id, false),
        };
        let capacity = self.0.info_size(id, stage);
        if capacity <= 0 {
            return Ok(());
        }
        let mut log = Vec::new();
        log.try_reserve_exact(capacity as usize)
            .map_err(|e| e.to_string())?;
        log.resize(capacity as usize, 0);
        let length = self.0.read_info(id, stage, &mut log);
        let text = &log[..length.clamp(0, capacity) as usize];
        error(diagnostic(name, text, "             └---"));
        Ok(())
    }
}
impl Drop for Check<'_> {
    fn drop(&mut self) {
        display::report_gl(Diagnostic::Leave, "", self.0.error());
    }
}

impl Source {
    fn load(&self, assets: &Installation, theme: &str) -> std::io::Result<Vec<u8>> {
        let path = assets.theme_path(theme, self.file)?;
        let mut line = b"Compiling shader ".to_vec();
        line.extend(assets.label(&path)?);
        record(System::OPENGL, Level::Info, &line);
        self.read(&path)
    }
}

impl Program {
    fn compile(&mut self, driver: &Driver, source: &Source, bytes: &[u8]) -> Result<(), String> {
        let file = source.file.rsplit('/').next().unwrap_or_default();
        let kind = match source.stage {
            Stage::Geometry => 0x8dd9,
            Stage::Vertex => 0x8b31,
            Stage::Fragment => 0x8b30,
        };
        let check = Check::enter(driver, "Shader::compile");
        if self.stages.is_empty() {
            self.stages.reserve(3);
        }
        let id = driver.new_stage(kind);
        if id == 0 {
            return Err(format!("{file}: Couldn't create shader."));
        }
        self.stages.push(id);
        check.at("glCreateShader");
        driver.upload(id, bytes).map_err(|e| e.to_string())?;
        check.at("glShaderSource");
        driver.compile(id);
        check.at("glCompileShader");
        let ok = driver.compiled(id);
        check.report(source.program, Object::Stage(id))?;
        if !ok {
            return Err(format!("{file}: Shader compile error."));
        }
        Ok(())
    }

    fn link(&mut self, driver: &Driver, name: &str) -> Result<(), String> {
        let check = Check::enter(driver, "Shader::link");
        if self.id != 0 {
            return Err("Shader already linked.".into());
        }
        self.id = driver.new_program();
        check.at("glCreateProgram");
        if self.id == 0 {
            return Err("Couldn't create shader program.".into());
        }
        for &stage in &self.stages {
            driver.attach(self.id, stage);
        }
        check.at("glAttachShader");
        driver.link(self.id);
        // Detach before querying status, even on a failed link.
        for &stage in &self.stages {
            driver.detach(self.id, stage);
        }
        let ok = driver.linked(self.id);
        check.report(name, Object::Program(self.id))?;
        if !ok {
            return Err("Something went wrong linking the shader program.".into());
        }
        check.at("glLinkProgram");
        Ok(())
    }

    fn bind(&self, driver: &Driver, buffer: u32, blocks: &Uniforms) -> Result<(), String> {
        driver.activate(self.id);
        driver.bind_uniforms(buffer);
        for (name, slot, offset, size) in [
            ("shaderMatrices", 7, 0, size_of::<Matrices>()),
            ("stereoParams", 8, blocks.stereo, size_of::<StereoParams>()),
            ("lyricColors", 9, blocks.lyrics, size_of::<LyricColors>()),
            ("danceNote", 10, blocks.dance, size_of::<DanceNote>()),
        ] {
            let index = driver
                .block_index(self.id, name)
                .map_err(|e| e.to_string())?;
            // A linked program can omit a block or optimize it away.
            if index == u32::MAX {
                continue;
            }
            let check = Check::enter(driver, "Shader::bindUniformBlocks");
            check.at("glBindBufferRange()");
            driver.bind_range(buffer, slot, offset, size);
            check.at("glUniformBlockBinding()");
            driver.bind_block(self.id, index, slot);
        }
        Ok(())
    }
}

impl Programs {
    // All programs in this context share the vertex layout and uniform
    // buffer. Resetting shaders must not invalidate either binding.
    pub(crate) fn init_buffers(&mut self) -> Result<(u32, Uniforms), String> {
        if let Some((buffers, blocks)) = &self.buffers {
            return Ok((buffers.uniforms, *blocks));
        }
        let blocks = display::uniforms(self.driver.uniform_alignment());
        let buffers = {
            let _check = Check::enter(&self.driver, "Initializing buffers");
            self.driver
                .create_buffers(&display::vertex_layout(), blocks.size)
                .map_err(|error| error.to_string())?
        };
        let uniforms = buffers.uniforms;
        self.buffers = Some((buffers, blocks));
        Ok((uniforms, blocks))
    }

    pub fn build(
        &mut self,
        stereo: bool,
        assets: &Installation,
        theme: &str,
    ) -> Result<Handles, String> {
        let (buffer, blocks) = self.init_buffers()?;
        for source in source_plan(stereo) {
            let program = self
                .entries
                .entry(Cow::Borrowed(source.program))
                .or_default();
            let bytes = source.load(assets, theme).map_err(|e| e.to_string())?;
            program.compile(&self.driver, &source, &bytes)?;
            if source.stage == Stage::Fragment {
                program.link(&self.driver, source.program)?;
                program.bind(&self.driver, buffer, &blocks)?;
            }
        }
        // Pass a compact set of handles to the renderer once per rebuild.
        Ok(Handles {
            color: self.entries["color"].id,
            texture: self.entries["texture"].id,
            object: self.entries["3dobject"].id,
            dance: self.entries["dancenote"].id,
            blocks,
        })
    }

    pub fn uniform(&mut self, program: &str, name: &str) -> Result<i32, String> {
        let entry = self
            .entries
            .entry(Cow::Owned(program.to_owned()))
            .or_default();
        {
            let _check = Check::enter(&self.driver, "Shader::bind");
            self.driver.activate(entry.id);
        }
        if let Some(&id) = entry.uniforms.get(name) {
            return Ok(id);
        }
        let id = self
            .driver
            .location(entry.id, name)
            .map_err(|e| e.to_string())?;
        if id == -1 {
            return Err(format!(
                "GLSL shader '{program}' uniform variable '{name}' not found."
            ));
        }
        entry.uniforms.insert(name.to_owned(), id);
        Ok(id)
    }

    pub fn reset(&mut self) {
        for program in self.entries.values() {
            self.driver.delete_program(program.id);
            for &id in &program.stages {
                self.driver.delete_stage(id);
            }
        }
        self.entries.clear();
    }
}

impl Drop for Programs {
    fn drop(&mut self) {
        if let Some((buffers, _)) = &self.buffers {
            if buffers.array != 0 {
                self.driver.delete_buffers(buffers);
            }
        }
        self.reset();
    }
}
