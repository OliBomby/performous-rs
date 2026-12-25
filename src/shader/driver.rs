//! Buffer and shader operations require the current OpenGL context.
use abistr::CStrPtr;
use std::{
    ffi::{CStr, c_void},
    marker::PhantomData,
};

use crate::gl::{self, ARRAY_BUFFER, One, UNIFORM_BUFFER};
const INFO_LOG_LENGTH: u32 = 0x8b84;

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
    safe fn performous_glEnableVertexAttribArray() -> extern "system" fn(u32);
    safe fn performous_glVertexAttribPointer() -> extern "system" fn(u32, i32, u32, u8, i32, Offset);
    safe fn performous_glDeleteBuffers() -> extern "system" fn(One, &u32);
    safe fn performous_glDeleteVertexArrays() -> extern "system" fn(One, &u32);
    safe fn performous_glCreateShader() -> extern "system" fn(u32) -> u32;
    safe fn performous_glShaderSource() -> extern "system" fn(u32, One, &CStrPtr<'_>, Terminated);
    safe fn performous_glCompileShader() -> extern "system" fn(u32);
    safe fn performous_glGetShaderiv() -> extern "system" fn(u32, ShaderParameter, &mut i32);
    safe fn performous_glCreateProgram() -> extern "system" fn() -> u32;
    safe fn performous_glAttachShader() -> extern "system" fn(u32, u32);
    safe fn performous_glLinkProgram() -> extern "system" fn(u32);
    safe fn performous_glDetachShader() -> extern "system" fn(u32, u32);
    safe fn performous_glGetProgramiv() -> extern "system" fn(u32, ProgramParameter, &mut i32);
    safe fn performous_glGetUniformBlockIndex() -> extern "system" fn(u32, CStrPtr<'_>) -> u32;
    safe fn performous_glBindBufferRange() -> extern "system" fn(u32, u32, u32, isize, isize);
    safe fn performous_glUniformBlockBinding() -> extern "system" fn(u32, u32, u32);
    safe fn performous_glDeleteShader() -> extern "system" fn(u32);
    safe fn performous_glDeleteProgram() -> extern "system" fn(u32);
}

fn terminated<'a>(bytes: &'a [u8], kind: &str) -> Result<CStrPtr<'a>, String> {
    if bytes.last() != Some(&0) {
        return Err(format!("Unterminated shader {kind}"));
    }
    // A name can contain a NUL before the final terminator. Keep using
    // the whole byte string as a cache key and pass just the prefix to GL.
    Ok(CStr::from_bytes_until_nul(bytes).expect("terminated").into())
}

pub(super) struct Buffers {
    array: u32,
    vertices: u32,
    pub(super) uniforms: u32,
}

pub(super) struct Driver {
    thread: PhantomData<*mut ()>,
}

impl Driver {
    pub(super) fn live() -> Self {
        Self { thread: PhantomData }
    }

    pub(super) fn uniform_alignment(&self) -> u32 {
        let mut alignment = 0;
        performous_glGetIntegerv()(Integer::UniformOffsetAlignment, &mut alignment);
        alignment as u32
    }
    pub(super) fn create_buffers(&self, bytes: usize) -> Buffers {
        const FLOAT: u32 = 0x1406;
        let (mut array, mut vertices, mut uniforms) = (0, 0, 0);
        performous_glGenVertexArrays()(One::Object, &mut array);
        performous_glBindVertexArray()(array);
        performous_glGenBuffers()(One::Object, &mut vertices);
        performous_glGenBuffers()(One::Object, &mut uniforms);
        self.bind_uniforms(uniforms);
        gl::reserve_uniforms(bytes);
        performous_glBindBuffer()(ARRAY_BUFFER, vertices);
        let layout = crate::display::vertex_layout();
        for (index, field) in layout.attributes.iter().enumerate() {
            let index = index as u32;
            performous_glEnableVertexAttribArray()(index);
            performous_glVertexAttribPointer()(
                index,
                field.components,
                FLOAT,
                0,
                layout.stride,
                Offset(std::ptr::without_provenance(field.offset)),
            );
        }
        Buffers {
            array,
            vertices,
            uniforms,
        }
    }

    pub(super) fn release_buffers(&self, buffers: Buffers) {
        if buffers.array == 0 {
            return;
        }
        performous_glBindBuffer()(ARRAY_BUFFER, 0);
        self.bind_uniforms(0);
        performous_glBindVertexArray()(0);
        performous_glDeleteBuffers()(One::Object, &buffers.vertices);
        performous_glDeleteBuffers()(One::Object, &buffers.uniforms);
        performous_glDeleteVertexArrays()(One::Object, &buffers.array);
    }

    pub(super) fn error(&self) -> u32 {
        gl::error()
    }
    pub(super) fn new_stage(&self, kind: u32) -> u32 {
        performous_glCreateShader()(kind)
    }
    pub(super) fn upload(&self, id: u32, bytes: &[u8]) -> Result<(), String> {
        let source = terminated(bytes, "source")?;
        performous_glShaderSource()(id, One::Object, &source, Terminated(std::ptr::null()));
        Ok(())
    }
    pub(super) fn compile(&self, id: u32) {
        performous_glCompileShader()(id);
    }
    pub(super) fn compiled(&self, id: u32) -> bool {
        let mut status = 0;
        performous_glGetShaderiv()(id, ShaderParameter::Compiled, &mut status);
        status == 1
    }
    pub(super) fn new_program(&self) -> u32 {
        performous_glCreateProgram()()
    }
    pub(super) fn attach(&self, program: u32, stage: u32) {
        performous_glAttachShader()(program, stage);
    }
    pub(super) fn link(&self, program: u32) {
        performous_glLinkProgram()(program);
    }
    pub(super) fn detach(&self, program: u32, stage: u32) {
        performous_glDetachShader()(program, stage);
    }
    pub(super) fn linked(&self, id: u32) -> bool {
        let mut status = 0;
        performous_glGetProgramiv()(id, ProgramParameter::Linked, &mut status);
        status == 1
    }
    pub(super) fn info_size(&self, id: u32, stage: bool) -> i32 {
        let mut size = 0;
        if stage {
            performous_glGetShaderiv()(id, ShaderParameter::LogLength, &mut size);
        } else {
            performous_glGetProgramiv()(id, ProgramParameter::LogLength, &mut size);
        }
        size
    }
    pub(super) fn read_info(&self, id: u32, stage: bool, bytes: &mut [u8]) -> i32 {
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
    pub(super) fn bind_uniforms(&self, buffer: u32) {
        performous_glBindBuffer()(UNIFORM_BUFFER, buffer);
    }
    pub(super) fn block_index(&self, program: u32, name: &[u8]) -> Result<u32, String> {
        Ok(performous_glGetUniformBlockIndex()(program, terminated(name, "name")?))
    }
    pub(super) fn bind_range(&self, buffer: u32, slot: u32, offset: usize, size: usize) {
        performous_glBindBufferRange()(UNIFORM_BUFFER, slot, buffer, offset as isize, size as isize);
    }
    pub(super) fn bind_block(&self, program: u32, index: u32, slot: u32) {
        performous_glUniformBlockBinding()(program, index, slot);
    }
    pub(super) fn delete_stage(&self, id: u32) {
        performous_glDeleteShader()(id);
    }
    pub(super) fn delete_program(&self, id: u32) {
        performous_glDeleteProgram()(id);
    }
}
