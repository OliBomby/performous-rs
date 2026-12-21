//! Operations on the current GL texture. A transfer plan and its
//! validated raster stay together through the last GL read.
use super::ffi::{Raster, Storage, Transfer, Wrap, WrapErrors};
use crate::gl::{self, One};
use std::marker::PhantomData;

const TEXTURE: u32 = 0x0de1;

pub(crate) struct TextureDriver(PhantomData<*mut ()>);
pub(super) struct Upload<'a> {
    frame: &'a Raster,
    transfer: Transfer,
}

impl<'a> Upload<'a> {
    pub(super) fn prepare(
        next: &mut Storage,
        frame: &'a Raster,
        premultiplied: bool,
        levels: u8,
    ) -> Result<Self, &'static str> {
        let transfer = next.transfer(frame, premultiplied, levels)?;
        frame.check_rows()?;
        Ok(Self { frame, transfer })
    }
}
impl std::ops::Deref for Upload<'_> {
    type Target = Transfer;
    fn deref(&self) -> &Transfer {
        &self.transfer
    }
}

#[repr(transparent)]
struct Pixels<'a>(*const u8, PhantomData<&'a [u8]>);
impl Pixels<'_> {
    fn empty() -> Self {
        Self(std::ptr::null(), PhantomData)
    }
}

// SAFETY: name generation and deletion take exactly one object. The
// transfer functions receive null for empty storage, or a complete
// raster with the matching GL format, type, dimensions and row pitch.
// The game uses GL's default unpack alignment and no pixel buffer.
gl::entry_points! {
    fn performous_glGenTextures() -> extern "system" fn(One, &mut u32);
    fn performous_glDeleteTextures() -> extern "system" fn(One, &u32);
    fn performous_glBindTexture() -> extern "system" fn(u32, u32);
    fn performous_glTexParameteri() -> extern "system" fn(u32, u32, i32);
    fn performous_glTexParameterf() -> extern "system" fn(u32, u32, f32);
    fn performous_glPixelStorei() -> extern "system" fn(u32, i32);
    fn performous_glTexImage2D()
    -> extern "system" fn(u32, i32, i32, i32, i32, i32, u32, u32, Pixels<'_>);
    fn performous_glTexSubImage2D()
    -> extern "system" fn(u32, i32, i32, i32, i32, i32, u32, u32, Pixels<'_>);
    fn performous_glGenerateMipmap() -> extern "system" fn(u32);
}

impl TextureDriver {
    pub(crate) fn current() -> &'static Self {
        &Self(PhantomData)
    }

    pub(super) fn create_texture(&self) -> u32 {
        let mut id = 0;
        performous_glGenTextures()(One::Object, &mut id);
        id
    }
    pub(super) fn delete_texture(&self, id: u32) {
        performous_glDeleteTextures()(One::Object, &id);
    }
    pub(super) fn bind_texture(&self, id: u32) {
        performous_glBindTexture()(TEXTURE, id);
    }
    pub(super) fn texture_error(&self) -> u32 {
        gl::error()
    }
    pub(super) fn filters(&self, minification: i32, magnification: i32) {
        const MIN_FILTER: u32 = 0x2801;
        const MAG_FILTER: u32 = 0x2800;
        performous_glTexParameteri()(TEXTURE, MIN_FILTER, minification);
        performous_glTexParameteri()(TEXTURE, MAG_FILTER, magnification);
    }
    pub(super) fn max_level(&self, level: u8) {
        const MAX_LEVEL: u32 = 0x813d;
        performous_glTexParameteri()(TEXTURE, MAX_LEVEL, level.into());
    }
    pub(super) fn anisotropy(&self, value: u8) {
        const MAX_ANISOTROPY_EXT: u32 = 0x84fe;
        performous_glTexParameterf()(TEXTURE, MAX_ANISOTROPY_EXT, value.into());
    }
    pub(super) fn unpack_swap(&self, swap: bool) {
        const UNPACK_SWAP_BYTES: u32 = 0x0cf0;
        performous_glPixelStorei()(UNPACK_SWAP_BYTES, swap.into());
    }
    #[cfg(feature = "desktop-sdl")]
    pub(super) fn define_empty(&self, width: i32, height: i32, format: u32, element: u32) {
        performous_glTexImage2D()(
            TEXTURE,
            0,
            format as i32,
            width,
            height,
            0,
            format,
            element,
            Pixels::empty(),
        );
    }
    pub(super) fn image(&self, upload: &Upload<'_>) {
        let frame = upload.frame;
        let width = frame.width as i32;
        let height = frame.height as i32;
        let pixels = if frame.pixels.is_empty() {
            Pixels::empty()
        } else {
            Pixels(frame.pixels.as_ptr(), PhantomData)
        };
        if upload.reuse {
            performous_glTexSubImage2D()(
                TEXTURE,
                0,
                0,
                0,
                width,
                height,
                upload.channels,
                upload.element,
                pixels,
            );
        } else {
            performous_glTexImage2D()(
                TEXTURE,
                0,
                upload.internal_format,
                width,
                height,
                0,
                upload.channels,
                upload.element,
                pixels,
            );
        }
    }
    pub(super) fn generate_mipmaps(&self) {
        performous_glGenerateMipmap()(TEXTURE);
    }
    pub(super) fn wrap(&self, mode: Wrap, changed: bool) -> WrapErrors {
        const WRAP_S: u32 = 0x2802;
        const WRAP_T: u32 = 0x2803;
        let bound = gl::error();
        let mut wrap = 0;
        if changed {
            performous_glTexParameteri()(TEXTURE, WRAP_S, mode.repr);
            performous_glTexParameteri()(TEXTURE, WRAP_T, mode.repr);
            wrap = gl::error();
        }
        WrapErrors { bound, wrap }
    }
    pub(super) fn draw_glyph(&self, id: u32, first: i32, mode: Wrap, changed: bool) -> WrapErrors {
        self.bind_texture(id);
        let errors = self.wrap(mode, changed);
        gl::draw(gl::TRIANGLE_STRIP, first, 4);
        errors
    }
}
