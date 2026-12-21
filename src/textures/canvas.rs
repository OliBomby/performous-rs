//! Shared ARGB storage for glyphs and SVG artwork.
use super::Raster;
use pangocairo::cairo::{Context, Format, ImageSurface};
use std::{cell::Cell, mem, rc::Rc};

impl Raster {
    pub(crate) fn paint_argb(
        &mut self,
        draw: impl FnOnce(&Context) -> Result<(), pangocairo::cairo::Error>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // resize bounds both dimensions to 16384. Check the allocation
        // before passing the signed stride and byte count to cairo-rs.
        let stride = self.width.checked_mul(4).ok_or("Invalid ARGB stride")?;
        if stride.checked_mul(self.height).map(|size| size as usize) != Some(self.pixels.len()) {
            return Err("Invalid ARGB buffer size".into());
        }
        let returned = Rc::new(Cell::default());
        let data = Pixels {
            bytes: mem::take(&mut self.pixels),
            returned: Rc::clone(&returned),
        };
        let surface = ImageSurface::create_for_data(
            data,
            Format::ARgb32,
            self.width as i32,
            self.height as i32,
            stride as i32,
        )?;
        let dc = Context::new(&surface)?;
        draw(&dc)?;
        surface.flush();
        drop(dc);
        drop(surface);
        self.pixels = returned.take().ok_or("Cairo retained the pixel buffer")?;
        Ok(())
    }
}

// cairo-rs requires owned storage. Return the allocation on release so
// the next draw can reuse it without copying or aliasing live pixels.
struct Pixels {
    bytes: Vec<u8>,
    returned: Rc<Cell<Option<Vec<u8>>>>,
}

impl AsMut<[u8]> for Pixels {
    fn as_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        self.returned.set(Some(mem::take(&mut self.bytes)));
    }
}
