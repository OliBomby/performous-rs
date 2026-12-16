use super::{
    ffi::{Layout, Raster, Storage, TextureDriver, Transfer, Wrap},
    upload::Sampler,
};
use crate::display::report_operation;
use std::cell::Cell;

/// Each texture carries its placement and its last successful transfer plan
/// on the display thread. No borrow survives a callback into OpenGL.
#[derive(Default)]
struct Resident {
    storage: Cell<Storage>,
    // A failed GL allocation can leave the old image intact, or leave
    // storage undefined. Never assume a subimage fits after such a failure.
    reallocate: Cell<bool>,
}

impl Resident {
    fn upload(
        &self,
        frame: &Raster,
        premultiplied: bool,
        levels: u8,
        submit: impl FnOnce(&Transfer, u8) -> [u32; 4],
    ) -> Result<bool, &'static str> {
        let mut next = if self.reallocate.get() {
            Storage::default()
        } else {
            self.storage.get()
        };
        let transfer = next.transfer(frame, premultiplied, levels)?;
        frame.check_rows()?;
        let [entry, parameters, anisotropy, finish] = submit(&transfer, next.levels);
        // Entry belongs to the previous GL operation. An optional sampler
        // setting can fail independently of the actual pixel transfer.
        self.reallocate.set(finish != 0 || parameters != 0);
        if finish == 0 {
            self.storage.set(next);
        }
        report_operation(
            "Texture::load",
            entry,
            &[
                ("glTexParameteri", parameters),
                ("MAX_ANISOTROPY_EXT", anisotropy),
            ],
            finish,
        );
        Ok(finish == 0)
    }

    fn place(&self, area: Layout) {
        self.storage.set(Storage {
            area,
            ..self.storage.get()
        });
    }

    fn extend(&self, levels: u8, submit: impl FnOnce(u8) -> [u32; 2]) {
        let mut next = self.storage.get();
        if next.extend_levels(levels) {
            let [entry, finish] = submit(next.levels);
            if finish == 0 {
                self.storage.set(next);
            }
            report_operation("Texture::ensureLevels", entry, &[], finish);
        }
    }
}

/// An OpenGL name and its sampling state belong to the display thread.
/// Both ordinary images and stereo attachments use the same lifetime.
pub(crate) struct GlTexture {
    sampler: Sampler,
    driver: &'static TextureDriver,
    id: u32,
}

impl Drop for GlTexture {
    fn drop(&mut self) {
        self.driver.delete_texture(self.id);
    }
}

impl GlTexture {
    pub(crate) fn new(driver: &'static TextureDriver) -> Self {
        Self {
            driver,
            id: driver.create_texture(),
            sampler: Sampler::default(),
        }
    }

    pub(crate) fn bind(&self) {
        self.driver.bind_texture(self.id);
    }

    // Stereo targets have no initial pixels and only level zero. Keep the
    // framebuffer's error checkpoints separate from regular image uploads.
    #[cfg(feature = "desktop-sdl")]
    pub(crate) fn allocate_base(&self, width: i32, height: i32, format: u32, element: u32) {
        self.bind();
        self.driver.define_empty(width, height, format, element);
        self.driver.max_level(0);
    }

    fn upload(&self, frame: &Raster, transfer: &Transfer, levels: u8) -> [u32; 4] {
        let gl = self.driver;
        let mut errors = [gl.texture_error(), 0, 0, 0];
        self.bind();
        if transfer.configure {
            gl.filters(transfer.min_filter, transfer.mag_filter);
            if transfer.set_max_level {
                gl.max_level(levels);
            }
            errors[1] = gl.texture_error();
            if transfer.anisotropy != 0 {
                gl.anisotropy(transfer.anisotropy);
                errors[2] = gl.texture_error();
            }
        }
        // Unpack state belongs to the context even on a reused movie texture.
        gl.unpack_swap(transfer.swap);
        if transfer.reuse {
            gl.update_image(frame, transfer);
        } else {
            gl.define_image(frame, transfer);
        }
        if levels != 0 {
            gl.generate_mipmaps();
        }
        errors[3] = gl.texture_error();
        errors
    }

    pub(crate) fn wrap(&self, mode: Wrap) {
        self.sampler
            .apply(mode, |changed| self.driver.wrap(mode, changed));
    }

    #[cfg(feature = "desktop-sdl")]
    pub(crate) fn name(&self) -> u32 {
        self.id
    }
}

/// Decoded images and glyphs also keep their last successful transfer.
pub struct Texture {
    gl: GlTexture,
    resident: Resident,
}

impl Texture {
    pub(crate) fn new(driver: &'static TextureDriver) -> Self {
        Self {
            gl: GlTexture::new(driver),
            resident: Resident::default(),
        }
    }

    pub(crate) fn bind(&self) {
        self.gl.bind()
    }

    pub(crate) fn wrap(&self, mode: Wrap) {
        self.gl.wrap(mode)
    }

    pub(crate) fn draw_glyph(&self, first: i32) {
        let mode = Wrap::Clamp;
        self.gl.sampler.apply(mode, |changed| {
            self.gl.driver.draw_glyph(self.gl.id, first, mode, changed)
        });
    }

    pub(crate) fn storage(&self) -> Storage {
        self.resident.storage.get()
    }

    pub(crate) fn place(&self, area: Layout) {
        self.resident.place(area);
    }

    pub(crate) fn upload(
        &self,
        frame: &Raster,
        premultiplied: bool,
        levels: u8,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(self
            .resident
            .upload(frame, premultiplied, levels, |transfer, count| {
                self.gl.upload(frame, transfer, count)
            })?)
    }

    pub(crate) fn ensure_levels(&self, levels: u8) {
        self.resident.extend(levels, |count| {
            let gl = self.gl.driver;
            let entry = gl.texture_error();
            self.gl.bind();
            gl.max_level(count);
            gl.generate_mipmaps();
            [entry, gl.texture_error()]
        });
    }
}

#[test]
fn placement_and_resize_follow_the_same_uploaded_image() {
    let image = Resident::default();
    let alias = &image;
    let other = Resident::default();
    image.extend(3, |_| panic!("empty image"));
    let mut frame = super::placeholder();
    image
        .upload(&frame, false, 1, |transfer, levels| {
            assert!(!transfer.reuse);
            assert_eq!(levels, 1);
            [0; 4]
        })
        .unwrap();
    let mut area = image.storage.get().area;
    area.aspect = 7.;
    alias.place(area);
    image.extend(3, |levels| {
        assert_eq!(levels, 3);
        [0; 2]
    });
    alias.extend(3, |_| panic!("duplicate extension"));
    assert_eq!(image.storage.get().area.aspect, 7.);
    assert!(other.storage.get().empty());
    let saved = frame.format;
    frame.format = super::ffi::Format { repr: 99 };
    assert!(
        image
            .upload(&frame, false, 1, |_, _| panic!("invalid format"))
            .is_err()
    );
    assert_eq!(alias.storage.get().levels, 3);
    assert_eq!(alias.storage.get().area.aspect, 7.);
    frame.format = saved;
    alias
        .upload(&frame, false, 3, |update, _| {
            assert!(update.reuse && !update.configure);
            [0; 4]
        })
        .unwrap();
    assert_eq!(image.storage.get().area.aspect, 1.);
}

#[test]
fn failed_movie_storage_is_reallocated_before_subimage_reuse() {
    let image = Resident::default();
    let frame = super::placeholder();
    let submit = |errors| {
        let mut reused = false;
        let uploaded = image
            .upload(&frame, false, 1, |transfer, _| {
                reused = transfer.reuse;
                errors
            })
            .unwrap();
        (uploaded, reused)
    };

    assert_eq!(submit([0, 0, 0, 0x0505]), (false, false));
    assert!(image.storage.get().empty());
    // An earlier operation's error has no bearing on the current transfer.
    assert_eq!(submit([0x0500, 0, 0, 0]), (true, false));
    assert_eq!(submit([0, 0, 0, 0x0505]), (false, true));
    assert_eq!(image.storage.get().levels, 1);
    assert_eq!(submit([0; 4]), (true, false));
    assert_eq!(submit([0; 4]), (true, true));
    image.extend(3, |_| [0, 0x0505]);
    assert_eq!(image.storage.get().levels, 1);
    image.extend(3, |_| [0; 2]);
    assert_eq!(image.storage.get().levels, 3);
}

#[test]
fn rejects_short_pixel_rows_before_changing_the_resident_texture() {
    use super::ffi::Format;
    let image = Resident::default();
    for (format, needed) in [
        (Format::Rgb, 21),
        (Format::Bgr, 21),
        (Format::Rgba, 24),
        (Format::Argb, 24),
    ] {
        let mut frame = Raster {
            width: 3,
            height: 2,
            format,
            pixels: vec![0; needed - 1],
            ..Default::default()
        };
        let before = image.storage.get();
        let result = image.upload(&frame, false, 1, |_, _| {
            panic!("short pixel row reached GL")
        });
        assert!(result.is_err());
        assert_eq!(image.storage.get().width, before.width);
        frame.pixels.push(0);
        assert!(image.upload(&frame, false, 1, |_, _| [0; 4]).unwrap());
    }
}
