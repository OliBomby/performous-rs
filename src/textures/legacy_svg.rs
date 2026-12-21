//! librsvg before 2.52 reports integer dimensions and scales the Cairo
//! context directly. Keep that sizing behavior for older distributions.
use super::ffi::{Format, Raster};
use crate::{assets, image};
use abistr::CStrPtr;
use std::{ffi::c_void, marker::PhantomData, ptr::NonNull};

#[repr(C)]
#[derive(Default)]
struct Dimensions {
    width: i32,
    height: i32,
    em: f64,
    ex: f64,
}

#[repr(transparent)]
struct Document(NonNull<c_void>);
#[repr(transparent)]
struct Handle<'a>(NonNull<c_void>, PhantomData<&'a Document>);
#[repr(transparent)]
struct Canvas<'a>(
    *mut pangocairo::cairo::ffi::cairo_t,
    PhantomData<&'a pangocairo::cairo::Context>,
);
impl<'a> From<&'a pangocairo::cairo::Context> for Canvas<'a> {
    fn from(dc: &'a pangocairo::cairo::Context) -> Self {
        Self(dc.to_raw_none(), PhantomData)
    }
}

// SAFETY: the GObject is owned by Document. Both the dimension query
// and synchronous draw borrow the document. Errors are ignored by this
// API, which reports the original filename on a failed open.
#[allow(unsafe_code)]
#[cfg_attr(not(performous_desktop), link(name = "rsvg-2"))]
unsafe extern "C" {
    safe fn rsvg_handle_new_from_file(
        path: CStrPtr<'_>,
        error: Option<&mut Option<NonNull<c_void>>>,
    ) -> Option<Document>;
    safe fn g_object_unref(object: NonNull<c_void>);
    safe fn g_error_free(error: NonNull<c_void>);
    safe fn rsvg_handle_get_dimensions(svg: Handle<'_>, size: &mut Dimensions);
    safe fn rsvg_handle_render_cairo(svg: Handle<'_>, dc: Canvas<'_>) -> i32;
}

impl Document {
    fn handle(&self) -> Handle<'_> {
        Handle(self.0, PhantomData)
    }
}
impl Drop for Document {
    fn drop(&mut self) {
        g_object_unref(self.0);
    }
}

pub(super) fn render_svg(path: &[u8], factor: f32, frame: &mut Raster) -> Result<(), String> {
    let file = assets::graphics_file(path).map_err(|e| e.to_string())?;
    let mut error = None;
    let doc = rsvg_handle_new_from_file(file.as_c_str().into(), Some(&mut error));
    let failure = || format!("Unable to load {}", file.to_string_lossy());
    if let Some(error) = error {
        g_error_free(error);
        return Err(failure());
    }
    let doc = doc.ok_or_else(failure)?;
    let mut dimensions = Dimensions::default();
    rsvg_handle_get_dimensions(doc.handle(), &mut dimensions);
    let size = image::svg_size(
        dimensions.width.into(),
        dimensions.height.into(),
        factor,
        false,
    )
    .map_err(|e| e.to_string())?;
    frame.resize(size.width, size.height)?;
    frame.format = Format::Argb;
    frame
        .paint_argb(|dc| {
            dc.scale(factor.into(), factor.into());
            rsvg_handle_render_cairo(doc.handle(), dc.into());
            Ok(())
        })
        .map_err(|e| e.to_string())
}
