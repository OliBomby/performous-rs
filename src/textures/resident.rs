use super::{
    Sampler,
    ffi::{Layout, Raster, Storage, Transfer, Wrap},
};
use crate::display::report_operation;
use std::cell::Cell;

/// Each texture carries its placement and its last successful transfer plan
/// on the display thread. No borrow survives a callback into OpenGL.
#[derive(Default)]
struct Resident {
    storage: Cell<Storage>,
}

impl Resident {
    fn prepare(
        &self,
        frame: &Raster,
        premultiplied: bool,
        levels: u8,
    ) -> Result<Transfer, &'static str> {
        let mut next = self.storage.get();
        let transfer = next.transfer(frame, premultiplied, levels)?;
        self.storage.set(next);
        Ok(transfer)
    }

    fn place(&self, area: Layout) {
        self.storage.set(Storage {
            area,
            ..self.storage.get()
        });
    }

    fn extend(&self, levels: u8) -> Option<u8> {
        let mut storage = self.storage.get();
        if !storage.extend_levels(levels) {
            return None;
        }
        self.storage.set(storage);
        Some(storage.levels)
    }
}

/// A single GL name with its display-thread state. Only the pixels cross
/// the decoder thread boundary. Repeated glyphs share the same texture.
pub struct Texture {
    sampler: Sampler,
    device: cxx::UniquePtr<super::ffi::DeviceTexture>,
    resident: Resident,
}

impl Texture {
    pub(crate) fn new(device: cxx::UniquePtr<super::ffi::DeviceTexture>) -> Self {
        Self {
            device,
            resident: Resident::default(),
            sampler: Sampler::default(),
        }
    }

    pub(crate) fn bind(&self) {
        self.device.bind_texture();
    }

    pub(crate) fn wrap(&self, mode: Wrap) {
        self.sampler
            .apply(mode, |changed| self.device.wrap(mode, changed));
    }

    pub(crate) fn draw_glyph(&self, first: i32) {
        let mode = Wrap::Clamp;
        self.sampler
            .apply(mode, |changed| self.device.draw_glyph(first, mode, changed));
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
    ) -> Result<(), Box<dyn std::error::Error>> {
        let transfer = self.resident.prepare(frame, premultiplied, levels)?;
        let [entry, parameters, anisotropy, finish] =
            self.device.upload(frame, &transfer, self.storage().levels);
        report_operation(
            "Texture::load",
            entry,
            &[
                ("glTexParameteri", parameters),
                ("MAX_ANISOTROPY_EXT", anisotropy),
            ],
            finish,
        );
        Ok(())
    }

    pub(crate) fn ensure_levels(&self, levels: u8) {
        if let Some(levels) = self.resident.extend(levels) {
            let [entry, finish] = self.device.ensure_levels(levels);
            report_operation("Texture::ensureLevels", entry, &[], finish);
        }
    }
}

#[test]
fn placement_and_resize_follow_the_same_uploaded_image() {
    let image = Resident::default();
    let alias = &image;
    let other = Resident::default();
    assert_eq!(image.extend(3), None);
    let mut frame = super::placeholder();
    assert!(!image.prepare(&frame, false, 1).unwrap().reuse);
    let mut area = image.storage.get().area;
    area.aspect = 7.;
    alias.place(area);
    assert_eq!(image.extend(3), Some(3));
    assert_eq!(alias.extend(3), None);
    assert_eq!(image.storage.get().area.aspect, 7.);
    assert!(other.storage.get().empty());
    let saved = frame.format;
    frame.format = super::ffi::Format { repr: 99 };
    assert!(image.prepare(&frame, false, 1).is_err());
    assert_eq!(alias.storage.get().levels, 3);
    assert_eq!(alias.storage.get().area.aspect, 7.);
    frame.format = saved;
    let update = alias.prepare(&frame, false, 3).unwrap();
    assert!(update.reuse && !update.configure);
    assert_eq!(image.storage.get().area.aspect, 1.);
}
