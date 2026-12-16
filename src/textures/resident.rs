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
                self.gl.driver.upload(self.gl.id, frame, transfer, count)
            })?)
    }

    pub(crate) fn ensure_levels(&self, levels: u8) {
        self.resident.extend(levels, |count| {
            self.gl.driver.ensure_levels(self.gl.id, count)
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
