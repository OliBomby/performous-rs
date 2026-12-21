//! The drawing operations used by menus, text and gameplay share a
//! current program, attribute array and uniform buffer.
use crate::{
    display::ffi::{DanceNote, LyricColors, Matrices, Matrix},
    gl::{self, TRIANGLE_STRIP, Uniform},
    textures::ffi::{BlendState, TextureDriver, Vertex},
};
use std::marker::PhantomData;

pub struct SpriteDraw {
    pub block: DanceNote,
    pub first: [i32; 2],
    pub counts: [i32; 2],
}

pub struct Painter(PhantomData<*mut ()>);
impl Painter {
    #[cfg(performous_desktop)]
    pub(crate) fn current() -> &'static Self {
        &Self(PhantomData)
    }

    pub(crate) fn texture_driver(&self) -> &'static TextureDriver {
        TextureDriver::current()
    }

    pub(crate) fn draw_error(&self) -> u32 {
        gl::error()
    }

    pub(crate) fn depth_test(&self, enabled: bool, clear: bool) {
        const DEPTH_TEST: u32 = 0x0b71;
        const DEPTH_BUFFER_BIT: u32 = 0x0100;
        if clear {
            gl::clear(DEPTH_BUFFER_BIT);
        }
        gl::enable(DEPTH_TEST, enabled);
    }

    pub(crate) fn use_program(&self, program: u32, restoring: bool) -> [u32; 2] {
        let checkpoint = || if restoring { 0 } else { gl::error() };
        let entry = checkpoint();
        gl::use_program(program);
        [entry, checkpoint()]
    }

    pub(crate) fn blend_func(&self, factors: &BlendState) {
        // SAFETY: GL receives only the two enum values.
        gl::entry_points! {
            fn performous_glBlendFunc() -> extern "system" fn(u32, u32);
        }
        performous_glBlendFunc()(factors.source, factors.destination);
    }

    pub(super) fn submit_arrays(&self, mode: u32, vertices: &[Vertex]) -> [u32; 3] {
        let entry = gl::error();
        let mut uploaded = 0;
        if !vertices.is_empty() {
            self.upload_vertices(vertices);
            uploaded = gl::error();
            gl::draw(mode, 0, vertices.len() as i32);
        }
        [entry, uploaded, gl::error()]
    }

    pub(super) fn upload_vertices(&self, vertices: &[Vertex]) {
        gl::vertices(vertices);
    }

    pub(super) fn draw_ranges(&self, first: &[i32], counts: &[i32]) {
        #[repr(transparent)]
        struct Ranges<'a>(*const i32, PhantomData<&'a [i32]>);
        impl<'a> From<&'a [i32]> for Ranges<'a> {
            fn from(slice: &'a [i32]) -> Self {
                Self(slice.as_ptr(), PhantomData)
            }
        }
        // SAFETY: the two slices stay live for the complete call. The
        // draw count is capped by the shorter of the two arrays.
        gl::entry_points! {
            fn performous_glMultiDrawArrays()
            -> extern "system" fn(u32, Ranges<'_>, Ranges<'_>, i32);
        }
        let count = first.len().min(counts.len()) as i32;
        performous_glMultiDrawArrays()(TRIANGLE_STRIP, first.into(), counts.into(), count);
    }

    pub(super) fn draw_sprite(&self, offset: usize, draw: &SpriteDraw) {
        draw.block.upload(offset);
        if draw.counts[1] != 0 {
            self.draw_ranges(&draw.first, &draw.counts);
        } else {
            gl::draw(TRIANGLE_STRIP, draw.first[0], draw.counts[0]);
        }
    }

    pub(crate) fn upload_matrices(&self, matrices: &Matrices) {
        matrices.upload(0);
    }
    pub(crate) fn upload_color(&self, offset: usize, color: &Matrix) {
        color.upload(offset);
    }
    pub(crate) fn lyric_colors(&self, offset: usize, colors: &LyricColors) {
        colors.upload(offset);
    }
}
