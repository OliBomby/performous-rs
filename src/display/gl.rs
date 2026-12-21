//! Window OpenGL operations. Only the display thread has a current
//! context. The surface owns no GL names and cannot cross threads.
use super::ffi::{Rect, StereoParams};
use abistr::CStrPtr;
use sdl2::video::GLContext;
use std::marker::PhantomData;

pub(crate) struct Surface(PhantomData<*mut ()>);
const BLEND: u32 = 0x0be2;
const FRAMEBUFFER: u32 = 0x8d40;

#[repr(i32)]
enum One {
    Object = 1,
}
#[repr(i32)]
enum Pair {
    Eyes = 2,
}
#[repr(isize)]
enum Block {
    Stereo = size_of::<StereoParams>() as isize,
}

// SAFETY: the C accessors expose libepoxy's current GLAPIENTRY pointers.
// Each declaration follows the corresponding GL prototype. Pointer calls
// take fixed-size borrows and use a matching element count or byte size.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn performous_glFinish() -> extern "system" fn();
    safe fn performous_glClear() -> extern "system" fn(u32);
    safe fn performous_glBufferSubData() -> extern "system" fn(u32, isize, Block, &StereoParams);
    safe fn performous_glActiveTexture() -> extern "system" fn(u32);
    safe fn performous_glClearColor() -> extern "system" fn(f32, f32, f32, f32);
    safe fn performous_glDisable() -> extern "system" fn(u32);
    safe fn performous_glEnable() -> extern "system" fn(u32);
    safe fn performous_glViewport() -> extern "system" fn(i32, i32, i32, i32);
    safe fn performous_glViewportArrayv() -> extern "system" fn(u32, Pair, &[f32; 8]);
    safe fn performous_glGenFramebuffers() -> extern "system" fn(One, &mut u32);
    safe fn performous_glIsFramebuffer() -> extern "system" fn(u32) -> u8;
    safe fn performous_glDeleteFramebuffers() -> extern "system" fn(One, &u32);
    safe fn performous_glBindFramebuffer() -> extern "system" fn(u32, u32);
    safe fn performous_glFramebufferTexture2D() -> extern "system" fn(u32, u32, u32, u32, i32);

    safe fn epoxy_has_gl_extension(name: CStrPtr<'_>) -> bool;
    safe fn epoxy_gl_version() -> i32;
}

impl Surface {
    #[cfg(performous_desktop)]
    pub(crate) fn current() -> &'static Self {
        &Self(PhantomData)
    }

    pub(crate) fn sync_gpu(&self) {
        performous_glFinish()();
    }
    pub(crate) fn blank(&self) {
        const COLOR: u32 = 0x4000;
        const DEPTH: u32 = 0x0100;
        performous_glClear()(COLOR | DEPTH);
    }
    pub(crate) fn setup(&self, offset: usize, params: &StereoParams) {
        const UNIFORM_BUFFER: u32 = 0x8a11;
        performous_glBufferSubData()(UNIFORM_BUFFER, offset as isize, Block::Stereo, params);
    }
    pub(crate) fn activate_main_texture(&self) {
        const TEXTURE0: u32 = 0x84c0;
        performous_glActiveTexture()(TEXTURE0);
    }
    pub(crate) fn clear_color(&self, &[r, g, b, a]: &[f32; 4]) {
        performous_glClearColor()(r, g, b, a);
    }
    pub(crate) fn disable_culling(&self) {
        const CULL_FACE: u32 = 0x0b44;
        performous_glDisable()(CULL_FACE);
    }
    pub(crate) fn enable_srgb(&self) {
        const FRAMEBUFFER_SRGB: u32 = 0x8db9;
        performous_glEnable()(FRAMEBUFFER_SRGB);
    }
    pub(crate) fn viewport(&self, rect: &Rect) {
        performous_glViewport()(rect.x, rect.y, rect.width, rect.height);
    }
    pub(crate) fn eye_viewports(&self, eyes: &[f32; 8]) {
        performous_glViewportArrayv()(1, Pair::Eyes, eyes);
    }
    pub(crate) fn create_buffer(&self) -> u32 {
        let mut id = 0;
        performous_glGenFramebuffers()(One::Object, &mut id);
        id
    }
    pub(crate) fn delete_buffer(&self, id: u32) {
        if performous_glIsFramebuffer()(id) != 0 {
            performous_glDeleteFramebuffers()(One::Object, &id);
        }
    }
    pub(crate) fn bind_framebuffer(&self, id: u32) {
        performous_glBindFramebuffer()(FRAMEBUFFER, id);
    }
    pub(crate) fn attach(&self, texture: u32, target: u32) {
        const DRAW_FRAMEBUFFER: u32 = 0x8ca9;
        const TEXTURE_2D: u32 = 0x0de1;
        performous_glFramebufferTexture2D()(DRAW_FRAMEBUFFER, target, TEXTURE_2D, texture, 0);
    }
    pub(crate) fn enable_blend(&self, enabled: bool) {
        if enabled {
            performous_glEnable()(BLEND);
        } else {
            performous_glDisable()(BLEND);
        }
    }

    pub(super) fn version(&self) -> i32 {
        epoxy_gl_version()
    }
    pub(super) fn viewport_array(&self) -> bool {
        epoxy_has_gl_extension(c"GL_ARB_viewport_array".into())
    }
    pub(super) fn anisotropic(&self) -> bool {
        epoxy_has_gl_extension(c"GL_EXT_texture_filter_anisotropic".into())
    }

    pub(super) fn info<'a>(&self, _context: &'a GLContext, field: u32) -> &'a [u8] {
        #[repr(transparent)]
        struct Field<'a>(u32, PhantomData<&'a GLContext>);
        // SAFETY: GL owns the terminated string until context destruction.
        // An unsupported field returns null, which maps to an empty slice.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            safe fn performous_glGetString() -> for<'a> extern "system" fn(Field<'a>) -> CStrPtr<'a>;
        }
        performous_glGetString()(Field(field, PhantomData)).to_units()
    }

    #[cfg(performous_desktop)]
    pub(crate) fn read_rgb(&self, frame: &mut crate::image::Screenshot) {
        #[repr(transparent)]
        struct Pixels<'a>(*mut u8, PhantomData<&'a mut [u8]>);
        // SAFETY: Screenshot validates the dimensions and owns every byte
        // of the four-byte-aligned rows. The game never changes PACK state
        // or binds a pixel pack buffer. GL completes readback synchronously.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            safe fn performous_glReadPixels()
            -> extern "system" fn(i32, i32, i32, i32, u32, u32, Pixels<'_>);
        }
        const RGB: u32 = 0x1907;
        const UNSIGNED_BYTE: u32 = 0x1401;
        let size = frame.size();
        let pixels = frame.pixels();
        assert_eq!(pixels.len(), size.rgb_stride() * size.height as usize);
        performous_glReadPixels()(
            0,
            0,
            size.width as i32,
            size.height as i32,
            RGB,
            UNSIGNED_BYTE,
            Pixels(pixels.as_mut_ptr(), PhantomData),
        );
    }
}
