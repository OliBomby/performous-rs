//! Pango lays out each phrase on the display thread. Cairo owns the
//! cleared ARGB buffer only until it has finished painting the glyphs.
use super::{
    AssetResult,
    ffi::{Font, Ink, Raster, TextSize},
};
use pangocairo::{
    FontMap,
    cairo::{Antialias, Context, FontType, Format, ImageSurface, LineCap, LineJoin, Operator},
    functions,
    pango::{Alignment, FontDescription, Layout, Style, TabAlign, TabArray, Weight},
    prelude::*,
};
use std::{borrow::Cow, cell::Cell, mem, rc::Rc};

#[cfg(feature = "desktop-sdl")]
pub(super) fn select_font_map() {
    use crate::logging::{
        ffi::{Level, System},
        record,
    };
    let map = FontMap::default();
    let info = |text: String| record(System::TEXT, Level::Info, text.as_bytes());
    info(format!("PangoCairo using font map={}.", map.type_().name()));
    let freetype = FontType::FontTypeFt;
    if map
        .dynamic_cast_ref::<FontMap>()
        .is_some_and(|m| m.font_type() == freetype)
    {
        return;
    }
    if let Some(map) =
        FontMap::for_font_type(freetype).and_then(|m| m.dynamic_cast::<FontMap>().ok())
    {
        FontMap::set_default(Some(&map));
        info(format!(
            "Switching to font map={}.",
            FontMap::default().type_().name()
        ));
    } else {
        record(
            System::TEXT,
            Level::Error,
            b"Can't switch to FreeType; fonts will be unavailable!",
        );
    }
}

// Pango stops at NUL and renders one replacement glyph per malformed
// byte, even for an incomplete multibyte sequence at the end of a label.
fn label(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = bytes.split(|&b| b == 0).next().unwrap_or_default();
    if let Ok(text) = str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(std::iter::repeat_n(
            char::REPLACEMENT_CHARACTER,
            chunk.invalid().len(),
        ));
    }
    Cow::Owned(text)
}

pub(super) struct TextLayout(Layout);

impl TextLayout {
    pub(super) fn new(font: &Font, family: &str) -> Self {
        let mut desc = FontDescription::new();
        desc.set_weight(match font.weight {
            800 => Weight::Ultrabold,
            700 => Weight::Bold,
            _ => Weight::Normal,
        });
        desc.set_style(match font.style {
            1 => Style::Oblique,
            2 => Style::Italic,
            _ => Style::Normal,
        });
        desc.set_family(family);
        desc.set_absolute_size(font.absolute_size.into());
        let layout = Layout::new(&FontMap::default().create_context());
        layout.set_alignment(match font.alignment {
            1 => Alignment::Center,
            2 => Alignment::Right,
            _ => Alignment::Left,
        });
        layout.set_font_description(Some(&desc));
        Self(layout)
    }

    pub(super) fn extents(&self, bytes: &[u8]) -> Result<TextSize, &'static str> {
        const LIMIT: &str = "Text exceeds the Pango layout limit";
        i32::try_from(bytes.len()).map_err(|_| LIMIT)?;
        let text = label(bytes);
        i32::try_from(text.len()).map_err(|_| LIMIT)?;
        self.0.set_text(&text);
        let (_, logical) = self.0.pixel_extents();
        Ok(TextSize {
            width: logical.width() as f32,
            height: logical.height() as f32,
        })
    }

    pub(super) fn clear_tabs(&self) {
        self.0.set_tabs(None);
    }

    pub(super) fn tabs(&self, stops: &[i32]) {
        let mut tabs = TabArray::new(stops.len() as i32, true);
        for (index, &stop) in stops.iter().enumerate() {
            tabs.set_tab(index as i32, TabAlign::Left, stop);
        }
        self.0.set_tabs(Some(&tabs));
    }

    pub(super) fn paint(&self, ink: &Ink, bitmap: &mut Raster) -> AssetResult<()> {
        // reset_text bounds both dimensions to 16384, so the byte count
        // and stride fit Cairo's signed arguments.
        let returned = Rc::new(Cell::default());
        let data = Pixels {
            bytes: mem::take(&mut bitmap.pixels),
            returned: Rc::clone(&returned),
        };
        let surface = ImageSurface::create_for_data(
            data,
            Format::ARgb32,
            bitmap.width as i32,
            bitmap.height as i32,
            (bitmap.width * 4) as i32,
        )?;
        let dc = Context::new(&surface)?;
        dc.set_antialias(Antialias::Fast);
        dc.set_operator(Operator::Source);
        dc.move_to(ink.inset.into(), ink.inset.into());
        functions::update_layout(&dc, &self.0);
        functions::layout_path(&dc, &self.0);
        let source = |rgba: [f32; 4]| {
            let [r, g, b, a] = rgba.map(f64::from);
            dc.set_source_rgba(r, g, b, a);
        };
        if ink.fill_enabled {
            source(ink.fill);
            dc.fill_preserve()?;
        }
        if ink.stroke_enabled {
            dc.set_line_join(match ink.join {
                1 => LineJoin::Round,
                2 => LineJoin::Bevel,
                _ => LineJoin::Miter,
            });
            dc.set_line_cap(match ink.cap {
                1 => LineCap::Round,
                2 => LineCap::Square,
                _ => LineCap::Butt,
            });
            dc.set_miter_limit(ink.miter_limit.into());
            dc.set_line_width(ink.border.into());
            source(ink.stroke);
            dc.stroke()?;
        }
        dc.status()?;
        surface.flush();
        drop(dc);
        drop(surface);
        bitmap.pixels = returned.take().ok_or("Cairo retained the glyph surface")?;
        Ok(())
    }
}

// cairo-rs requires owned storage. Return the allocation on release so
// the next syllable can reuse it without copying or aliasing live pixels.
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

#[test]
fn label_repairs_each_invalid_byte_and_stops_at_nul() {
    assert_eq!(label(b"a\xe2\x82Z\0tail"), "a��Z");
    assert!(matches!(label("Zoë".as_bytes()), Cow::Borrowed("Zoë")));
}

#[test]
fn raster_reuses_cleared_pixels_and_preserves_tab_and_outline_behavior() {
    let font = super::font("start", "bold", "italic", 16., 1.75, 1.).unwrap();
    let layout = TextLayout::new(&font, "Sans");
    let plain = layout.extents(b"a\tb").unwrap();
    layout.tabs(&[plain.width as i32 + 64]);
    assert!(layout.extents(b"a\tb").unwrap().width >= plain.width + 64.);
    layout.clear_tabs();
    assert_eq!(layout.extents(b"a\tb").unwrap().width, plain.width);

    let ink = Ink {
        fill: [1., 0., 0., 1.],
        stroke: [0., 0., 1., 1.],
        inset: font.border / 2.,
        border: font.border,
        miter_limit: 2.,
        join: 1,
        cap: 2,
        fill_enabled: true,
        stroke_enabled: true,
    };
    let mut image = Raster::default();
    let width = f64::from(plain.width + ink.border);
    let height = f64::from(plain.height + ink.border);
    image.reset_text(width, height).unwrap();
    let storage = image.pixels.as_ptr();
    layout.paint(&ink, &mut image).unwrap();
    assert_eq!(image.pixels.as_ptr(), storage);
    let pixels = image.pixels.as_chunks::<4>().0;
    assert!(pixels.iter().any(|&p| u32::from_ne_bytes(p) == 0xffff0000));
    assert!(pixels.iter().any(|&p| u32::from_ne_bytes(p) == 0xff0000ff));
    layout.extents(b"").unwrap();
    image.reset_text(width, height).unwrap();
    layout.paint(&ink, &mut image).unwrap();
    assert!(image.pixels.iter().all(|&b| b == 0));
}
