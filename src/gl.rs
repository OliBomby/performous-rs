//! Shared GL operations. Buffer data is borrowed only until the
//! synchronous upload returns, including when a nested screen draws.
use crate::{
    display::ffi::{DanceNote, LyricColors, Matrices, Matrix, StereoParams},
    textures::ffi::Vertex,
};
use std::{ffi::c_void, marker::PhantomData};

pub(crate) const TRIANGLE_STRIP: u32 = 0x0005;
pub(crate) const ARRAY_BUFFER: u32 = 0x8892;
pub(crate) const UNIFORM_BUFFER: u32 = 0x8a11;
const DYNAMIC_DRAW: u32 = 0x88e8;

#[repr(i32)]
pub(crate) enum One {
    Object = 1,
}

#[repr(transparent)]
struct Data<'a>(*const c_void, PhantomData<&'a [u8]>);
impl<'a> Data<'a> {
    fn from_slice<T>(slice: &'a [T]) -> Self {
        Self(slice.as_ptr().cast(), PhantomData)
    }
}

// Only the desktop linker supplies the libepoxy accessors. Standalone
// Cargo builds exercise layout and transfer plans without a GL context.
macro_rules! entry_points {
    ($(fn $name:ident() -> $proc:ty;)*) => {
        #[cfg(performous_desktop)]
        #[allow(unsafe_code)]
        unsafe extern "C" {
            $(safe fn $name() -> $proc;)*
        }

        $(
            #[cfg(not(performous_desktop))]
            #[allow(non_snake_case)]
            fn $name() -> $proc {
                unreachable!("GL requires a desktop context")
            }
        )*
    };
}
pub(crate) use entry_points;

// SAFETY: libepoxy dispatches through the current context. Each buffer
// size comes from the same slice as the pointer, except that an empty
// allocation passes null. No GL call here retains a pointer.
entry_points! {
    fn performous_glGetError() -> extern "system" fn() -> u32;
    fn performous_glClear() -> extern "system" fn(u32);
    fn performous_glDisable() -> extern "system" fn(u32);
    fn performous_glEnable() -> extern "system" fn(u32);
    fn performous_glUseProgram() -> extern "system" fn(u32);
    fn performous_glBufferData() -> extern "system" fn(u32, isize, Data<'_>, u32);
    fn performous_glBufferSubData() -> extern "system" fn(u32, isize, isize, Data<'_>);
    fn performous_glDrawArrays() -> extern "system" fn(u32, i32, i32);
}

pub(crate) fn error() -> u32 {
    performous_glGetError()()
}

pub(crate) fn clear(mask: u32) {
    performous_glClear()(mask);
}

pub(crate) fn enable(capability: u32, enabled: bool) {
    if enabled {
        performous_glEnable()(capability);
    } else {
        performous_glDisable()(capability);
    }
}

pub(crate) fn use_program(id: u32) {
    performous_glUseProgram()(id);
}

pub(crate) fn reserve_uniforms(bytes: usize) {
    performous_glBufferData()(
        UNIFORM_BUFFER,
        bytes as isize,
        Data(std::ptr::null(), PhantomData),
        DYNAMIC_DRAW,
    );
}

pub(crate) fn vertices(vertices: &[Vertex]) {
    const _: () = assert!(size_of::<Vertex>() == 12 * size_of::<f32>());
    performous_glBufferData()(
        ARRAY_BUFFER,
        size_of_val(vertices) as isize,
        Data::from_slice(vertices),
        DYNAMIC_DRAW,
    );
}

// Uniform blocks have explicit padding and compile-time layout checks
// in display.rs. Only those blocks can be submitted through this API.
pub(crate) trait Uniform {
    fn upload(&self, offset: usize);
}
macro_rules! uniforms {
    ($($ty:ty),*) => {$(
        impl Uniform for $ty {
            fn upload(&self, offset: usize) {
                performous_glBufferSubData()(UNIFORM_BUFFER, offset as isize,
                    size_of::<Self>() as isize, Data::from_slice(std::slice::from_ref(self)));
            }
        }
    )*};
}
uniforms!(DanceNote, LyricColors, Matrices, Matrix, StereoParams);

pub(crate) fn draw(mode: u32, first: i32, count: i32) {
    performous_glDrawArrays()(mode, first, count);
}
