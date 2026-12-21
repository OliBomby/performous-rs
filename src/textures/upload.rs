//! Storage and pixel transfer rules for the OpenGL texture adapter.
use super::ffi::{Blend, BlendState, Format, Layout, Raster, Transfer, Wrap, WrapErrors};
use crate::image::MAX_DIMENSION;
use std::cell::Cell;

#[derive(Debug, Copy, Clone, Default)]
pub struct Storage {
    pub area: Layout,
    pub width: u32,
    pub height: u32,
    pub blend: Blend,
    pub levels: u8,
}

// The active GL context and all texture uploads share the display thread.
// Replacing the context sets the filter before any texture is configured.
thread_local! {
    static ANISOTROPY: Cell<u8> = const { Cell::new(0) };
}

#[cfg(any(feature = "desktop-sdl", test))]
pub(crate) fn set_anisotropy(supported: bool) {
    ANISOTROPY.set(if supported { 16 } else { 0 });
}

/// The wrap mode follows the texture, even when it is rebound after a
/// different glyph, quad or stereo pass.
#[derive(Default)]
pub(crate) struct Sampler(Cell<Option<Wrap>>);

impl Sampler {
    pub(crate) fn apply(&self, mode: Wrap, submit: impl FnOnce(bool) -> WrapErrors) {
        use crate::display::{Marker, report_marker};
        let changed = self.select_wrap(mode);
        let errors = submit(changed);
        // A failed bind or either rejected axis leaves the effective
        // parameters unknown. Retry both axes on the next draw.
        if errors.bound != 0 || errors.wrap != 0 {
            self.0.set(None);
        }
        // No nested draw can observe a successful bind before a wrap
        // change. Preserve both checkpoints whenever binding failed.
        if !changed || errors.bound != 0 {
            report_marker(Marker::Bound, errors.bound);
        }
        if changed {
            report_marker(Marker::Wrap, errors.wrap);
        }
    }

    fn select_wrap(&self, mode: Wrap) -> bool {
        self.0.replace(Some(mode)) != Some(mode)
    }
}

impl Raster {
    /// Cairo draws directly into this surface. Clear the retained prefix
    /// after a successful resize, even when two syllables have equal size.
    pub(crate) fn reset_text(&mut self, width: f64, height: f64) -> Result<(), String> {
        let valid = 0.0..f64::from(MAX_DIMENSION + 1);
        if !valid.contains(&width) || !valid.contains(&height) {
            return Err("Invalid text bitmap dimensions".into());
        }
        let previous = self.pixels.len();
        self.resize(width as u32, height as u32)?;
        let retained = previous.min(self.pixels.len());
        self.pixels[..retained].fill(0);
        self.format = Format::Argb;
        Ok(())
    }

    // GL_UNPACK_ALIGNMENT is four. The last row needs only its active
    // pixels. JPEG, camera and movie buffers may have different padding.
    pub(super) fn check_rows(&self) -> Result<(), &'static str> {
        if self.width > MAX_DIMENSION || self.height > MAX_DIMENSION {
            return Err("Invalid texture dimensions");
        }
        if self.height == 0 {
            return Ok(());
        }
        let bytes = match self.format {
            Format::Rgb | Format::Bgr => 3,
            Format::Argb | Format::Rgba => 4,
            _ => return Err("Unknown pixel format"),
        };
        let row = self.width as usize * bytes;
        let pitch = row.next_multiple_of(4);
        if self.pixels.len() < (self.height as usize - 1) * pitch + row {
            return Err("Incomplete texture pixels");
        }
        Ok(())
    }

    pub(crate) fn drawn_area(&self) -> super::ffi::Layout {
        *super::layout(self.aspect).fixed_width(1.)
    }

    /// Repack the decoder's contiguous rows using the same GL_RGB pitch
    /// as the original scanline destinations. CMYK output used four bytes
    /// per pixel even though its next row also started at the RGB pitch.
    pub(super) fn align_jpeg(&mut self, row: usize) {
        let pitch = crate::image::ffi::Size {
            width: self.width,
            height: self.height,
        }
        .rgb_stride();
        let height = self.height as usize;
        self.format = Format::Rgb;
        if row < pitch {
            // Expand backwards so moving a row cannot overwrite the next.
            for y in (0..height).rev() {
                self.pixels.copy_within(y * row..(y + 1) * row, y * pitch);
                self.pixels[y * pitch + row..(y + 1) * pitch].fill(0);
            }
        } else if row > pitch && height > 0 {
            for y in 1..height {
                self.pixels.copy_within(y * row..(y + 1) * row, y * pitch);
            }
            self.pixels[(height - 1) * pitch + row..].fill(0);
        }
    }

    /// JPEG writes padded RGB rows, still images and Cairo need four
    /// bytes per pixel. A failed resize leaves the previous image intact.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(format!("Image too large: {width}x{height}"));
        }
        super::resize_pixels(&mut self.pixels, width as usize * height as usize * 4)?;
        self.width = width;
        self.height = height;
        self.aspect = width as f32 / height as f32;
        Ok(())
    }
}

/// Black RGB texel with the same four-byte row alignment as decoded JPEGs.
pub fn placeholder() -> Raster {
    Raster {
        format: Format::Rgb,
        width: 1,
        height: 1,
        aspect: 1.0,
        pixels: vec![0; 4],
        ..Raster::default()
    }
}

pub fn text_raster(width: f64, height: f64) -> Result<Raster, String> {
    let mut image = Raster::default();
    image.reset_text(width, height)?;
    Ok(image)
}

// OpenGL pixel formats and element types. The adapter passes the values
// directly to glTexImage2D and glTexSubImage2D.
const ONE: u32 = 1;
const SRC_ALPHA: u32 = 0x0302;
const ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const RGB: u32 = 0x1907;
const RGBA: u32 = 0x1908;
const SRGB_ALPHA: i32 = 0x8c42;
const BGR: u32 = 0x80e0;
const BGRA: u32 = 0x80e1;
const UNSIGNED_BYTE: u32 = 0x1401;
const UNSIGNED_INT_8_8_8_8: u32 = 0x8035;
const NEAREST: i32 = 0x2600;
const LINEAR: i32 = 0x2601;
const LINEAR_MIPMAP_NEAREST: i32 = 0x2701;
const MAX_LEVEL: u8 = 4;

/// Movie quads span the canvas width and keep the padded image aspect.
/// Round the reduction up so the nearest mip selection always has both
/// candidate levels. Stereo can halve the height of each eye's viewport.
pub fn video_levels(width: u32, screen_width: f32, stereo: bool) -> u8 {
    if stereo || !screen_width.is_finite() || screen_width < 1. {
        return MAX_LEVEL;
    }
    let mut span = screen_width.floor();
    let mut level = 0;
    while span < width as f32 && level < MAX_LEVEL {
        span *= 2.;
        level += 1;
    }
    level
}

impl Default for Blend {
    fn default() -> Self {
        Self::Empty
    }
}

impl BlendState {
    // The blend factors survive glDisable(GL_BLEND) between stereo eyes.
    // They belong to the context, independent of the current shader.
    pub(crate) fn blend(&mut self, mode: Blend) -> bool {
        let factors = match mode {
            Blend::Alpha => (SRC_ALPHA, ONE_MINUS_SRC_ALPHA),
            Blend::Premultiplied => (ONE, ONE_MINUS_SRC_ALPHA),
            Blend::Additive => (ONE, ONE),
            _ => return false,
        };
        if (self.source, self.destination) == factors {
            return false;
        }
        (self.source, self.destination) = factors;
        true
    }
}

/// Compute the upload against the last committed texture, including the
/// initial placeholder. No target state changes if preparing the frame fails.
#[cfg(feature = "native-tests")]
pub(crate) fn upload_image(
    image: &super::ffi::ImageTarget,
    frame: &Raster,
    premultiplied: bool,
    levels: u8,
) -> Result<(), Box<dyn std::error::Error>> {
    let previous = image.snapshot();
    let mut storage = Storage {
        area: Layout::default(),
        width: previous.width,
        height: previous.height,
        blend: previous.blend,
        levels: previous.levels,
    };
    let transfer = storage.transfer(frame, premultiplied, levels)?;
    let snapshot = super::ffi::Snapshot {
        width: storage.width,
        height: storage.height,
        blend: storage.blend,
        levels: storage.levels,
    };
    Ok(image.submit(frame, &snapshot, &transfer)?)
}

impl Storage {
    /// Use the decoded dimensions for storage and the source aspect for
    /// drawing. A padded row must not stretch the image on screen.
    pub fn transfer(
        &mut self,
        frame: &Raster,
        premultiplied: bool,
        levels: u8,
    ) -> Result<Transfer, &'static str> {
        let plan = self.upload(
            frame.width,
            frame.height,
            frame.format,
            premultiplied,
            levels,
        )?;
        self.area = frame.drawn_area();
        Ok(plan)
    }

    pub fn upload(
        &mut self,
        width: u32,
        height: u32,
        format: Format,
        premultiplied: bool,
        levels: u8,
    ) -> Result<Transfer, &'static str> {
        let (channels, element, swap) = match format {
            Format::Rgb => (RGB, UNSIGNED_BYTE, false),
            Format::Bgr => (BGR, UNSIGNED_BYTE, true),
            Format::Rgba => (RGBA, UNSIGNED_BYTE, false),
            Format::Argb => (BGRA, UNSIGNED_INT_8_8_8_8, true),
            _ => return Err("Unknown pixel format"),
        };
        // Cairo already premultiplies the coverage of each glyph.
        let blend = if width == 0 || height == 0 {
            Blend::Empty
        } else if premultiplied {
            Blend::Premultiplied
        } else {
            Blend::Alpha
        };
        let reuse = blend != Blend::Empty
            && self.width == width
            && self.height == height
            && self.blend == blend;
        // Filter and mip settings live on the texture, whereas byte order
        // belongs to the individual upload. A resized window may change the
        // mip limit even while we reuse the same base image.
        let levels = if premultiplied {
            0
        } else {
            levels.min(MAX_LEVEL)
        };
        let configure = !reuse || self.levels != levels;
        *self = Self {
            area: self.area,
            width,
            height,
            blend,
            levels,
        };
        // Only direct Cairo text is premultiplied and linear. Cached SVGs
        // follow the same sRGB path as other queued images and movies.
        Ok(Transfer {
            internal_format: if premultiplied {
                RGBA as i32
            } else {
                SRGB_ALPHA
            },
            set_max_level: configure && !premultiplied,
            channels,
            element,
            swap,
            reuse,
            configure,
            anisotropy: if configure { ANISOTROPY.get() } else { 0 },
            min_filter: if premultiplied {
                LINEAR
            } else {
                LINEAR_MIPMAP_NEAREST
            },
            mag_filter: if premultiplied { NEAREST } else { LINEAR },
        })
    }

    /// Resizing a window during a pause can require more levels without
    /// another decoded frame. A larger window can use the current chain.
    pub fn extend_levels(&mut self, requested: u8) -> bool {
        let levels = requested.min(MAX_LEVEL);
        if self.empty() || levels <= self.levels {
            return false;
        }
        self.levels = levels;
        true
    }

    pub(crate) fn empty(&self) -> bool {
        self.blend == Blend::Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_glyph_keeps_only_the_last_executed_checkpoint() {
        use crate::display::{diagnostic, ffi::Diagnostic as D};
        let sampler = Sampler::default();
        for (mode, expected_change, stage) in [
            (Wrap::Clamp, true, "repeat mode"),
            (Wrap::Clamp, false, "texture"),
            (Wrap::Repeat, true, "repeat mode"),
        ] {
            diagnostic(D::Enter, "quad", 0);
            sampler.apply(mode, |changed| {
                assert_eq!(changed, expected_change);
                WrapErrors::default()
            });
            let msg = diagnostic(D::Enter, "draw", 0x0500);
            diagnostic(D::Leave, "", 0);
            diagnostic(D::Leave, "", 0);
            assert_eq!(
                msg,
                format!("quad after {stage}: draw before starting: Invalid enum")
            );
        }
    }
    #[test]
    fn blend_factors_follow_movies_text_and_stereo_compositing_per_window() {
        let mut state = BlendState::default();
        for (mode, changed, source, destination) in [
            (Blend::Alpha, true, 0x302, 0x303),
            (Blend::Alpha, false, 0x302, 0x303),
            (Blend::Premultiplied, true, 1, 0x303),
            (Blend::Premultiplied, false, 1, 0x303),
            (Blend::Empty, false, 1, 0x303),
            (Blend::Additive, true, 1, 1),
            (Blend::Alpha, true, 0x302, 0x303),
        ] {
            assert_eq!(state.blend(mode), changed);
            assert_eq!((state.source, state.destination), (source, destination));
        }
        assert!(BlendState::default().blend(Blend::Alpha));
    }

    #[test]
    fn texture_wrap_retries_after_failed_bind_or_parameter_change() {
        use crate::display::{diagnostic, ffi::Diagnostic as D};
        for errors in [
            WrapErrors {
                bound: 0x0502,
                wrap: 0,
            },
            WrapErrors {
                bound: 0,
                wrap: 0x0500,
            },
        ] {
            let sampler = Sampler::default();
            diagnostic(D::Enter, "quad", 0);
            sampler.apply(Wrap::Repeat, |changed| {
                assert!(changed);
                errors
            });
            for expected in [true, false] {
                sampler.apply(Wrap::Repeat, |changed| {
                    assert_eq!(changed, expected);
                    WrapErrors::default()
                });
            }
            diagnostic(D::Leave, "", 0);
        }
    }

    #[test]
    fn texture_wrap_tracks_each_object_across_rebinds() {
        let first = Sampler::default();
        let second = Sampler::default();
        assert!(first.select_wrap(Wrap::Repeat));
        assert!(second.select_wrap(Wrap::Repeat));
        assert!(!first.select_wrap(Wrap::Repeat));
        assert!(first.select_wrap(Wrap::Clamp));
        assert!(!second.select_wrap(Wrap::Repeat));
        assert!(!first.select_wrap(Wrap::Clamp));
    }

    #[test]
    fn anisotropy_follows_the_context_and_only_changes_on_configuration() {
        let mut storage = Storage::default();
        let pixels = placeholder();
        set_anisotropy(true);
        assert_eq!(storage.transfer(&pixels, false, 1).unwrap().anisotropy, 16);
        assert_eq!(storage.transfer(&pixels, false, 1).unwrap().anisotropy, 0);
        assert_eq!(storage.transfer(&pixels, true, 0).unwrap().anisotropy, 16);
        set_anisotropy(false);
        assert_eq!(storage.transfer(&pixels, false, 1).unwrap().anisotropy, 0);
    }

    #[test]
    fn upload_selects_blending_and_only_extends_an_existing_mip_chain() {
        let mut storage = Storage::default();
        assert!(storage.empty());
        assert!(!storage.extend_levels(4));
        let mut pixels = placeholder();
        storage.transfer(&pixels, false, 1).unwrap();
        assert_eq!(storage.blend, Blend::Alpha);
        assert!(!storage.extend_levels(1));
        assert!(storage.extend_levels(7));
        assert_eq!(storage.levels, 4);
        pixels.format = Format::Argb;
        assert!(!storage.transfer(&pixels, true, 4).unwrap().reuse);
        assert_eq!(storage.blend, Blend::Premultiplied);
        assert_eq!(storage.levels, 0);
        pixels.height = 0;
        storage.transfer(&pixels, false, 1).unwrap();
        assert!(storage.empty());
        assert!(!storage.extend_levels(2));
    }

    #[test]
    fn successive_syllables_reuse_clean_pixels_until_the_phrase_ends() {
        let mut bitmap = text_raster(24., 9.).unwrap();
        let allocation = bitmap.pixels.as_ptr();
        for width in [24, 6, 18, 0, 23] {
            bitmap.pixels.fill(0x71);
            bitmap.reset_text(f64::from(width), 9.).unwrap();
            assert_eq!(bitmap.pixels.len(), width as usize * 9 * 4);
            assert_eq!(bitmap.pixels.as_ptr(), allocation);
            assert!(bitmap.pixels.iter().all(|&b| b == 0));
        }
        bitmap.pixels.fill(0x35);
        assert!(bitmap.reset_text(f64::INFINITY, 5.).is_err());
        assert_eq!(bitmap.pixels.as_ptr(), allocation);
        assert!(bitmap.pixels.iter().all(|&b| b == 0x35));
    }

    #[test]
    fn text_surface_uses_truncated_dimensions_and_native_cairo_format() {
        let bitmap = text_raster(9.999, 5.).unwrap();
        assert_eq!((bitmap.width, bitmap.height), (9, 5));
        assert_eq!(bitmap.format, Format::Argb);
        assert_eq!(bitmap.aspect, 9. / 5.);
        assert_eq!(bitmap.pixels, vec![0; 180]);
        for bad in [-0.1, f64::NAN, f64::INFINITY, 16385.] {
            assert!(text_raster(bad, 1.).is_err());
            assert!(text_raster(1., bad).is_err());
        }
        assert_eq!(text_raster(16384.9, 0.).unwrap().width, 16384);
    }

    #[test]
    fn jpeg_rows_use_the_gl_rgb_alignment_within_the_raster_allocation() {
        let mut raster = Raster::default();
        for (width, stride) in [(1, 4), (2, 8), (3, 12), (4, 12), (5, 16), (641, 1924)] {
            raster.resize(width, 3).unwrap();
            let row = width as usize * 3;
            raster.pixels[..row * 3].fill(123);
            raster.align_jpeg(row);
            for y in 0..3 {
                assert!(
                    raster.pixels[y * stride..y * stride + row]
                        .iter()
                        .all(|&b| b == 123)
                );
                assert!(
                    raster.pixels[y * stride + row..(y + 1) * stride]
                        .iter()
                        .all(|&b| b == 0)
                );
            }
            assert_eq!(raster.format, Format::Rgb);
            assert_eq!(raster.pixels.len(), width as usize * 3 * 4);
            assert!(stride * 3 <= raster.pixels.len());
        }
    }

    #[test]
    fn growing_a_raster_preserves_pixels_and_rejects_oversize_before_mutation() {
        let mut bitmap = Raster::default();
        bitmap.resize(1, 1).unwrap();
        bitmap.pixels[0] = 45;
        bitmap.resize(2, 1).unwrap();
        assert_eq!(
            bitmap.resize(32768, 32769).unwrap_err(),
            "Image too large: 32768x32769"
        );
        assert_eq!(bitmap.pixels, [45, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(bitmap.aspect, 2.);
    }
}
