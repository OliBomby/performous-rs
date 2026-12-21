//! Calls use the current OpenGL context. A test can substitute a recorder
//! to force GL errors at a particular point in program construction.
use abistr::CStrPtr;
use std::{
    ffi::{CStr, c_void},
    marker::PhantomData,
};

const ARRAY_BUFFER: u32 = 0x8892;
const UNIFORM_BUFFER: u32 = 0x8a11;
const INFO_LOG_LENGTH: u32 = 0x8b84;

#[repr(i32)]
enum One {
    Object = 1,
}
#[repr(u32)]
enum Integer {
    UniformOffsetAlignment = 0x8a34,
}
#[repr(u32)]
enum ShaderParameter {
    Compiled = 0x8b81,
    LogLength = INFO_LOG_LENGTH,
}
#[repr(u32)]
enum ProgramParameter {
    Linked = 0x8b82,
    LogLength = INFO_LOG_LENGTH,
}
#[repr(transparent)]
struct Empty(*const c_void);
#[repr(transparent)]
struct Offset(*const c_void);
#[repr(transparent)]
struct Terminated(*const i32);

// SAFETY: the C functions return the current libepoxy entry points.
// Generate/delete operations take one object. Parameter queries here
// write exactly one integer. Shader source and names are terminated
// and copied synchronously. Vertex pointers are offsets in a bound VBO.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn performous_glGetIntegerv() -> extern "system" fn(Integer, &mut i32);
    safe fn performous_glGenVertexArrays() -> extern "system" fn(One, &mut u32);
    safe fn performous_glBindVertexArray() -> extern "system" fn(u32);
    safe fn performous_glGenBuffers() -> extern "system" fn(One, &mut u32);
    safe fn performous_glBindBuffer() -> extern "system" fn(u32, u32);
    safe fn performous_glBufferData() -> extern "system" fn(u32, isize, Empty, u32);
    safe fn performous_glEnableVertexAttribArray() -> extern "system" fn(u32);
    safe fn performous_glVertexAttribPointer() -> extern "system" fn(u32, i32, u32, u8, i32, Offset);
    safe fn performous_glDeleteBuffers() -> extern "system" fn(One, &u32);
    safe fn performous_glDeleteVertexArrays() -> extern "system" fn(One, &u32);
    safe fn performous_glGetError() -> extern "system" fn() -> u32;
    safe fn performous_glCreateShader() -> extern "system" fn(u32) -> u32;
    safe fn performous_glShaderSource() -> extern "system" fn(u32, One, &CStrPtr<'_>, Terminated);
    safe fn performous_glCompileShader() -> extern "system" fn(u32);
    safe fn performous_glGetShaderiv() -> extern "system" fn(u32, ShaderParameter, &mut i32);
    safe fn performous_glCreateProgram() -> extern "system" fn() -> u32;
    safe fn performous_glAttachShader() -> extern "system" fn(u32, u32);
    safe fn performous_glLinkProgram() -> extern "system" fn(u32);
    safe fn performous_glDetachShader() -> extern "system" fn(u32, u32);
    safe fn performous_glGetProgramiv() -> extern "system" fn(u32, ProgramParameter, &mut i32);
    safe fn performous_glUseProgram() -> extern "system" fn(u32);
    safe fn performous_glGetUniformBlockIndex() -> extern "system" fn(u32, CStrPtr<'_>) -> u32;
    safe fn performous_glBindBufferRange() -> extern "system" fn(u32, u32, u32, isize, isize);
    safe fn performous_glUniformBlockBinding() -> extern "system" fn(u32, u32, u32);
    safe fn performous_glGetUniformLocation() -> extern "system" fn(u32, CStrPtr<'_>) -> i32;
    safe fn performous_glDeleteShader() -> extern "system" fn(u32);
    safe fn performous_glDeleteProgram() -> extern "system" fn(u32);
}

fn terminated<'a>(bytes: &'a [u8], kind: &str) -> Result<CStrPtr<'a>, String> {
    if bytes.last() != Some(&0) {
        return Err(format!("Unterminated shader {kind}"));
    }
    // A name can contain a NUL before the final terminator. Keep using
    // the whole byte string as a cache key and pass just the prefix to GL.
    Ok(CStr::from_bytes_until_nul(bytes)
        .expect("terminated")
        .into())
}

pub(super) struct Driver {
    thread: PhantomData<*mut ()>,
    #[cfg(feature = "native-tests")]
    fixture: Option<cxx::UniquePtr<super::ffi::Driver>>,
}

macro_rules! fixture {
    ($this:ident.$method:ident($($arg:expr),*)) => {
        #[cfg(feature = "native-tests")]
        if let Some(driver) = &$this.fixture {
            return driver.$method($($arg),*);
        }
    };
}

impl Driver {
    #[cfg(performous_desktop)]
    pub(super) fn live() -> Self {
        Self {
            thread: PhantomData,
            #[cfg(feature = "native-tests")]
            fixture: None,
        }
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn scripted(driver: cxx::UniquePtr<super::ffi::Driver>) -> Self {
        Self {
            thread: PhantomData,
            fixture: Some(driver),
        }
    }

    pub(super) fn uniform_alignment(&self) -> u32 {
        fixture!(self.uniform_alignment());
        let mut alignment = 0;
        performous_glGetIntegerv()(Integer::UniformOffsetAlignment, &mut alignment);
        alignment as u32
    }
    pub(super) fn new_array(&self) -> u32 {
        fixture!(self.new_array());
        let mut id = 0;
        performous_glGenVertexArrays()(One::Object, &mut id);
        id
    }
    pub(super) fn bind_array(&self, id: u32) {
        fixture!(self.bind_array(id));
        performous_glBindVertexArray()(id);
    }
    pub(super) fn new_buffer(&self) -> u32 {
        fixture!(self.new_buffer());
        let mut id = 0;
        performous_glGenBuffers()(One::Object, &mut id);
        id
    }
    pub(super) fn reserve_uniforms(&self, bytes: usize) {
        fixture!(self.reserve_uniforms(bytes));
        const DYNAMIC_DRAW: u32 = 0x88e8;
        performous_glBufferData()(
            UNIFORM_BUFFER,
            bytes as isize,
            Empty(std::ptr::null()),
            DYNAMIC_DRAW,
        );
    }
    pub(super) fn bind_vertices(&self, id: u32) {
        fixture!(self.bind_vertices(id));
        performous_glBindBuffer()(ARRAY_BUFFER, id);
    }
    pub(super) fn attribute(&self, index: u32, components: i32, stride: i32, offset: usize) {
        fixture!(self.attribute(index, components, stride, offset));
        const FLOAT: u32 = 0x1406;
        performous_glEnableVertexAttribArray()(index);
        performous_glVertexAttribPointer()(
            index,
            components,
            FLOAT,
            0,
            stride,
            Offset(std::ptr::without_provenance(offset)),
        );
    }
    pub(super) fn delete_buffer(&self, id: u32) {
        fixture!(self.delete_buffer(id));
        performous_glDeleteBuffers()(One::Object, &id);
    }
    pub(super) fn delete_array(&self, id: u32) {
        fixture!(self.delete_array(id));
        performous_glDeleteVertexArrays()(One::Object, &id);
    }
    pub(super) fn error(&self) -> u32 {
        fixture!(self.error());
        performous_glGetError()()
    }
    pub(super) fn new_stage(&self, kind: u32) -> u32 {
        fixture!(self.new_stage(kind));
        performous_glCreateShader()(kind)
    }
    pub(super) fn upload(&self, id: u32, bytes: &[u8]) -> Result<(), String> {
        #[cfg(feature = "native-tests")]
        if let Some(driver) = &self.fixture {
            return driver.upload(id, bytes).map_err(|e| e.to_string());
        }
        let source = terminated(bytes, "source")?;
        performous_glShaderSource()(id, One::Object, &source, Terminated(std::ptr::null()));
        Ok(())
    }
    pub(super) fn compile(&self, id: u32) {
        fixture!(self.compile(id));
        performous_glCompileShader()(id);
    }
    pub(super) fn compiled(&self, id: u32) -> bool {
        fixture!(self.compiled(id));
        let mut status = 0;
        performous_glGetShaderiv()(id, ShaderParameter::Compiled, &mut status);
        status == 1
    }
    pub(super) fn new_program(&self) -> u32 {
        fixture!(self.new_program());
        performous_glCreateProgram()()
    }
    pub(super) fn attach(&self, program: u32, stage: u32) {
        fixture!(self.attach(program, stage));
        performous_glAttachShader()(program, stage);
    }
    pub(super) fn link(&self, program: u32) {
        fixture!(self.link(program));
        performous_glLinkProgram()(program);
    }
    pub(super) fn detach(&self, program: u32, stage: u32) {
        fixture!(self.detach(program, stage));
        performous_glDetachShader()(program, stage);
    }
    pub(super) fn linked(&self, id: u32) -> bool {
        fixture!(self.linked(id));
        let mut status = 0;
        performous_glGetProgramiv()(id, ProgramParameter::Linked, &mut status);
        status == 1
    }
    pub(super) fn info_size(&self, id: u32, stage: bool) -> i32 {
        fixture!(self.info_size(id, stage));
        let mut size = 0;
        if stage {
            performous_glGetShaderiv()(id, ShaderParameter::LogLength, &mut size);
        } else {
            performous_glGetProgramiv()(id, ProgramParameter::LogLength, &mut size);
        }
        size
    }
    pub(super) fn read_info(&self, id: u32, stage: bool, bytes: &mut [u8]) -> i32 {
        fixture!(self.read_info(id, stage, bytes));
        #[repr(transparent)]
        struct Log<'a>(*mut u8, PhantomData<&'a mut [u8]>);
        type Read = extern "system" fn(u32, i32, &mut i32, Log<'_>);
        // SAFETY: capacity comes from the same exclusive buffer, originally
        // allocated from the driver's positive signed log length.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            safe fn performous_glGetShaderInfoLog() -> Read;
            safe fn performous_glGetProgramInfoLog() -> Read;
        }
        let read = if stage {
            performous_glGetShaderInfoLog()
        } else {
            performous_glGetProgramInfoLog()
        };
        let mut length = 0;
        let size = i32::try_from(bytes.len()).expect("GL log capacity");
        read(id, size, &mut length, Log(bytes.as_mut_ptr(), PhantomData));
        length
    }
    pub(super) fn activate(&self, program: u32) {
        fixture!(self.activate(program));
        performous_glUseProgram()(program);
    }
    pub(super) fn bind_uniforms(&self, buffer: u32) {
        fixture!(self.bind_uniforms(buffer));
        performous_glBindBuffer()(UNIFORM_BUFFER, buffer);
    }
    pub(super) fn block_index(&self, program: u32, name: &[u8]) -> Result<u32, String> {
        #[cfg(feature = "native-tests")]
        if let Some(driver) = &self.fixture {
            return driver.block_index(program, name).map_err(|e| e.to_string());
        }
        Ok(performous_glGetUniformBlockIndex()(
            program,
            terminated(name, "name")?,
        ))
    }
    pub(super) fn bind_range(&self, buffer: u32, slot: u32, offset: usize, size: usize) {
        fixture!(self.bind_range(buffer, slot, offset, size));
        performous_glBindBufferRange()(
            UNIFORM_BUFFER,
            slot,
            buffer,
            offset as isize,
            size as isize,
        );
    }
    pub(super) fn bind_block(&self, program: u32, index: u32, slot: u32) {
        fixture!(self.bind_block(program, index, slot));
        performous_glUniformBlockBinding()(program, index, slot);
    }
    pub(super) fn location(&self, program: u32, name: &[u8]) -> Result<i32, String> {
        #[cfg(feature = "native-tests")]
        if let Some(driver) = &self.fixture {
            return driver.location(program, name).map_err(|e| e.to_string());
        }
        Ok(performous_glGetUniformLocation()(
            program,
            terminated(name, "name")?,
        ))
    }
    pub(super) fn delete_stage(&self, id: u32) {
        fixture!(self.delete_stage(id));
        performous_glDeleteShader()(id);
    }
    pub(super) fn delete_program(&self, id: u32) {
        fixture!(self.delete_program(id));
        performous_glDeleteProgram()(id);
    }
}
