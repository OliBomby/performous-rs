//! Pango lays out each phrase on the display thread. Cairo owns the
//! cleared ARGB buffer only until it has finished painting the glyphs.
use super::{
    AssetResult,
    types::{Font, Ink, Raster, TextSize},
};
use pangocairo::{
    FontMap,
    cairo::{
        self, Antialias, Context, FontType, Format, ImageSurface, LineCap, LineJoin, Operator,
    },
    functions,
    pango::{
        Alignment, AttrList, AttrShape, FontDescription, GlyphString, Layout, Rectangle, Style,
        TabAlign, TabArray, Weight,
    },
    prelude::*,
};
use std::borrow::Cow;

pub(super) fn select_font_map() {
    use crate::logging::{
        record,
        types::{Level, System},
    };
    // A previous map can still cache faces from the old Fontconfig database.
    FontMap::set_default(None);
    let map = FontMap::default();
    let info = |text: String| record(System::Text, Level::Info, text.as_bytes());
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
            System::Text,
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
        self.measure(bytes, None)
    }

    pub(super) fn lyric_extents(
        &self,
        bytes: &[u8],
        font: &Font,
    ) -> Result<TextSize, &'static str> {
        self.measure(bytes, Some(font))
    }

    fn measure(&self, bytes: &[u8], lyrics: Option<&Font>) -> Result<TextSize, &'static str> {
        const LIMIT: &str = "Text exceeds the Pango layout limit";
        const EXTRA_WORD_SPACE_EM: f32 = 0.2;
        i32::try_from(bytes.len()).map_err(|_| LIMIT)?;
        let text = label(bytes);
        i32::try_from(text.len()).map_err(|_| LIMIT)?;
        // The layout is reused for different syllables and for the joined line.
        // Widen only explicit word spaces, preserving the original byte offsets.
        self.0.set_attributes(None);
        if let Some(font) = lyrics
            && text.contains(' ')
        {
            self.0.set_text(" ");
            let (_, mut space) = self.0.extents();
            // Pango shape coordinates are relative to the baseline.
            space.set_y(space.y() - self.0.baseline());
            space.set_width(
                space.width() + (EXTRA_WORD_SPACE_EM * font.absolute_size).round() as i32,
            );
            let attrs = AttrList::new();
            for (index, _) in text.match_indices(' ') {
                let mut attr = AttrShape::new(&Rectangle::new(0, 0, 0, 0), &space);
                attr.set_start_index(index as u32);
                attr.set_end_index(index as u32 + 1);
                attrs.insert(attr);
            }
            self.0.set_attributes(Some(&attrs));
        }
        self.0.set_text(&text);
        let (_, logical) = self.0.pixel_extents();
        Ok(TextSize {
            width: logical.width() as f32,
            height: logical.height() as f32,
        })
    }

    // A glyph can extend past its advance (e.g. the ear of Goblin's g).
    // Pad symmetrically to preserve the layout center and allow filtering.
    pub(super) fn padding(&self, ink: &Ink) -> [f32; 2] {
        let (bounds, logical) = self.0.pixel_extents();
        let join = if ink.stroke_enabled && ink.join == 0 {
            ink.inset * (ink.miter_limit - 1.).max(0.)
        } else {
            0.
        };
        let pad = |start: i32, extent: i32, advance: i32| {
            let overhang = (-start).max(start + extent - advance).max(0);
            overhang as f32 + join.ceil() + 1.
        };
        [
            pad(bounds.x(), bounds.width(), logical.width()),
            pad(bounds.y(), bounds.height(), logical.height()),
        ]
    }

    pub(super) fn clear_tabs(&self) {
        self.0.set_tabs(None);
    }

    /// Left edge of a UTF-8 byte range in the shaped line, in raster pixels.
    pub(super) fn range_left(&self, start: usize, end: usize) -> Option<f32> {
        let line = self.0.line_readonly(0)?;
        let ranges = line.x_ranges(start.try_into().ok()?, end.try_into().ok()?);
        ranges
            .iter()
            .min()
            .map(|&x| x as f32 / pangocairo::pango::SCALE as f32)
    }

    pub(super) fn tabs(&self, stops: &[i32]) {
        let mut tabs = TabArray::new(stops.len() as i32, true);
        for (index, &stop) in stops.iter().enumerate() {
            tabs.set_tab(index as i32, TabAlign::Left, stop);
        }
        self.0.set_tabs(Some(&tabs));
    }

    pub(super) fn paint(
        &self,
        ink: &Ink,
        bitmap: &mut Raster,
        padding: [f32; 2],
        radius: f32,
    ) -> AssetResult<()> {
        bitmap.paint_argb(|dc| {
            dc.set_antialias(Antialias::Fast);
            dc.set_operator(Operator::Source);
            dc.translate(padding[0].into(), padding[1].into());
            dc.move_to(ink.inset.into(), ink.inset.into());
            functions::update_layout(dc, &self.0);
            functions::layout_path(dc, &self.0);
            // Alpha stores the silhouette and red stores the union of the
            // inset fills. Only the lyrics need these masks after upload.
            if ink.stroke_enabled && ink.border > 0. {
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
                dc.set_source_rgb(0., 0., 0.);
                if ink.fill_enabled {
                    dc.fill_preserve()?;
                }
                dc.stroke()?;
                if ink.fill_enabled {
                    self.glyph_fills(dc, ink.inset.into(), radius)?;
                }
            } else if ink.fill_enabled {
                dc.set_source_rgb(1., 0., 0.);
                dc.fill()?;
            }
            dc.status()
        })
    }

    // Use the glyphs Pango already shaped, including their offsets, fallback
    // fonts and advances. Splitting the original text would lose ligatures.
    fn glyph_fills(&self, dc: &Context, inset: f64, radius: f32) -> Result<(), cairo::Error> {
        let pixels = |n: i32| f64::from(n) / f64::from(pangocairo::pango::SCALE);
        let mut glyph = GlyphString::new();
        glyph.set_size(1);
        dc.set_source_rgb(1., 0., 0.);
        dc.set_operator(Operator::Over);
        let mut iter = self.0.iter();
        loop {
            if let Some(run) = iter.run_readonly() {
                let font = run.item().analysis().font();
                let mut x = inset + pixels(iter.run_extents().1.x());
                let y = inset + pixels(iter.baseline());
                for info in run.glyph_string().glyph_info() {
                    glyph.glyph_info_mut()[0] = *info;
                    dc.move_to(x, y);
                    functions::glyph_string_path(dc, &font, &mut glyph);
                    inset_glyph(dc, radius)?;
                    x += pixels(info.geometry().width());
                }
            }
            if !iter.next_run() {
                return dc.status();
            }
        }
    }
}

impl Ink {
    // Labels don't change color per syllable. Bake both disjoint coverages
    // into the existing premultiplied ARGB texture once, including at edges.
    pub(super) fn colorize(&self, bitmap: &mut Raster) {
        let premultiply = |[r, g, b, a]: [f32; 4]| [a, r * a, g * a, b * a];
        let fill = premultiply(self.fill);
        let stroke = premultiply(self.stroke);
        for pixel in bitmap.pixels.as_chunks_mut::<4>().0 {
            let [alpha, red, _, _] = u32::from_ne_bytes(*pixel).to_be_bytes();
            if alpha == 0 {
                continue;
            }
            let outline = f32::from(alpha - red);
            let argb = std::array::from_fn(|i| {
                (fill[i] * f32::from(red) + stroke[i] * outline).round() as u8
            });
            *pixel = u32::from_be_bytes(argb).to_ne_bytes();
        }
    }
}

// A glyph can have overlapping contours of its own (e.g. Goblin's m).
// Inset the filled silhouette, so interior path segments never become edges.
fn inset_glyph(dc: &Context, radius: f32) -> Result<(), cairo::Error> {
    let (left, top, right, bottom) = dc.path_extents()?;
    if left == right || top == bottom {
        dc.new_path();
        return Ok(());
    }
    let path = dc.copy_path()?;
    dc.new_path();
    // Leave room for one exterior pixel plus the full erosion kernel.
    let pad = f64::from(radius.ceil()) + 1.;
    let x = left.floor() - pad;
    let y = top.floor() - pad;
    let width = (right.ceil() - x + pad) as i32;
    let height = (bottom.ceil() - y + pad) as i32;
    let raster = |rule| {
        let surface = ImageSurface::create(Format::A8, width, height)?;
        let glyph = Context::new(&surface)?;
        glyph.set_antialias(Antialias::Best);
        glyph.set_tolerance(0.01);
        glyph.set_fill_rule(rule);
        glyph.translate(-x, -y);
        glyph.append_path(&path);
        glyph.fill()?;
        Ok::<_, cairo::Error>(surface)
    };
    let mut mask = raster(cairo::FillRule::Winding)?;
    let stride = mask.stride() as usize;
    let borrow_error = |error| match error {
        cairo::BorrowError::Cairo(error) => error,
        cairo::BorrowError::NonExclusive => cairo::Error::InvalidStatus,
    };
    {
        let mut pixels = mask.data().map_err(borrow_error)?;
        let parity = raster(cairo::FillRule::EvenOdd)?
            .take_data()
            .map_err(borrow_error)?;
        if *pixels != *parity {
            preserve_gaps(&mut pixels, &parity, stride);
        }
        erode(&mut pixels, stride, radius);
    }
    dc.mask_surface(&mask, x, y)
}

// Two loops can touch along a fraction of a pixel, interrupting a
// hairline gap (Goblin's g). Only continue gaps between visible edges.
// A buried contour or a solid overlap is still part of the glyph.
fn preserve_gaps(fill: &mut [u8], parity: &[u8], stride: usize) {
    for (step, across) in [(1, stride), (stride, 1)] {
        // A crossing can fall between samples or shift to the next row.
        // The scratch surface has at least two transparent pixels of padding.
        let exposed = |mask: &[u8], i: usize| {
            mask[i] < 255 || mask[i - across] < 255 || mask[i + across] < 255
        };
        let contact = |mask: &[u8], i: usize| mask[i] == 255 && (1..255).contains(&parity[i]);
        for start in 2 * stride..fill.len() - 2 * stride {
            if !contact(fill, start) || contact(fill, start - step) {
                continue;
            }
            if !exposed(fill, start - step) && !exposed(fill, start - 2 * step) {
                continue;
            }
            let mut end = start + step;
            while contact(fill, end) {
                end += step;
            }
            if exposed(fill, end) || exposed(fill, end + step) {
                for i in (start..end).step_by(step) {
                    fill[i] = parity[i];
                }
            }
        }
    }
}

// Each boundary pixel limits the coverage of nearby pixels according to
// their distance from the edge. Partial coverage carries the subpixel offset.
fn erode(pixels: &mut [u8], stride: usize, radius: f32) {
    if radius <= 0. {
        return;
    }
    let reach = radius.ceil() as isize;
    let mut kernel = Vec::new();
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let distance = ((dx * dx + dy * dy) as f32).sqrt();
            if distance < radius + 1. {
                let limit = ((distance - radius) * 255.).round() as i32;
                let offset = (dy + reach) as usize * stride + (dx + reach) as usize;
                kernel.push((offset, limit));
            }
        }
    }
    let original = pixels.to_vec();
    let margin = reach as usize * (stride + 1);
    for i in margin..pixels.len() - margin {
        let alpha = original[i];
        if alpha == 255
            || (alpha == 0
                && original[i - 1] == 0
                && original[i + 1] == 0
                && original[i - stride] == 0
                && original[i + stride] == 0)
        {
            continue;
        }
        for &(offset, limit) in &kernel {
            let p = &mut pixels[i - margin + offset];
            *p = (*p).min((limit + i32::from(alpha)).clamp(0, 255) as u8);
        }
    }
}

#[test]
fn label_repairs_each_invalid_byte_and_stops_at_nul() {
    assert_eq!(label(b"a\xe2\x82Z\0tail"), "a��Z");
    assert!(matches!(label("Zoë".as_bytes()), Cow::Borrowed("Zoë")));
}

#[test]
fn lyric_spaces_widen_without_moving_the_baseline_or_affecting_labels() {
    let font = super::font("start", "normal", "normal", 40., 3., 1.).unwrap();
    let layout = TextLayout::new(&font, "Sans");
    let words = "déjà vu".as_bytes();
    let plain = layout.extents(words).unwrap();
    let baseline = layout.0.baseline();
    let spaced = layout.lyric_extents(words, &font).unwrap();
    assert_eq!(spaced.width - plain.width, 8. * font.scale);
    assert_eq!(spaced.height, plain.height);
    assert_eq!(layout.0.baseline(), baseline);
    assert_eq!(layout.extents(words).unwrap().width, plain.width);

    let word = b"brightly";
    let plain = layout.extents(word).unwrap();
    assert_eq!(
        layout.lyric_extents(word, &font).unwrap().width,
        plain.width
    );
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
    layout.paint(&ink, &mut image, [0.; 2], ink.inset).unwrap();
    ink.colorize(&mut image);
    assert_eq!(image.pixels.as_ptr(), storage);
    let pixels = image.pixels.as_chunks::<4>().0;
    assert!(pixels.iter().any(|&p| u32::from_ne_bytes(p) == 0xffff0000));
    assert!(pixels.iter().any(|&p| u32::from_ne_bytes(p) == 0xff0000ff));
    layout.extents(b"").unwrap();
    image.reset_text(width, height).unwrap();
    layout.paint(&ink, &mut image, [0.; 2], ink.inset).unwrap();
    ink.colorize(&mut image);
    assert!(image.pixels.iter().all(|&b| b == 0));
}

#[test]
fn an_overlapping_glyph_cannot_cut_into_its_neighbors_fill() {
    use pangocairo::pango::{AttrInt, SCALE};
    let font = super::font("start", "bold", "normal", 40., 3., 1.).unwrap();
    let layout = TextLayout::new(&font, "Sans");
    let ink = Ink {
        fill: [1.; 4],
        stroke: [0., 0., 0., 1.],
        inset: font.border / 2.,
        border: font.border,
        miter_limit: 4.,
        join: 0,
        cap: 0,
        fill_enabled: true,
        stroke_enabled: true,
    };
    let size = layout.lyric_extents(b"H", &font).unwrap();
    let render = || {
        let mut image = Raster::default();
        image
            .reset_text(
                (2. * size.width + ink.border).into(),
                (size.height + ink.border).into(),
            )
            .unwrap();
        layout
            .paint(&ink, &mut image, [0.; 2], font.fill_inset())
            .unwrap();
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&p| u32::from_ne_bytes(p).to_be_bytes()[1])
            .collect::<Vec<_>>()
    };
    let single = render();
    assert!(single.contains(&255));
    layout.lyric_extents(b"HH", &font).unwrap();
    // Force the second stem across the first letter's crossbar even on
    // systems where the default font has generous side bearings.
    let attrs = AttrList::new();
    attrs.insert(AttrInt::new_letter_spacing(
        -(size.width as i32 / 2) * SCALE,
    ));
    layout.0.set_attributes(Some(&attrs));
    let pair = render();
    assert!(pair.iter().zip(&single).any(|(both, first)| both > first));
    assert!(
        pair.iter().zip(&single).all(|(both, first)| both >= first),
        "the second glyph erased part of the first"
    );
}

#[test]
fn inset_ignores_contours_inside_the_filled_glyph() {
    let mut image = Raster::default();
    image.reset_text(40., 32.).unwrap();
    image
        .paint_argb(|dc| {
            // Like the bottom serifs of Goblin's lowercase m, these contours
            // overlap within a single glyph. Only the outside is an edge.
            dc.rectangle(2., 2., 22., 28.);
            dc.rectangle(16., 2., 22., 28.);
            dc.set_source_rgb(1., 0., 0.);
            inset_glyph(dc, 4.5)
        })
        .unwrap();
    let row = &image.pixels.as_chunks::<4>().0[16 * 40..17 * 40];
    let coverage = |i: usize| u32::from_ne_bytes(row[i]).to_be_bytes()[1];
    assert!(
        (7..33).all(|x| coverage(x) == 255),
        "a hidden contour cut into the fill"
    );
    assert_eq!(coverage(5), 0);
    assert!((126..=129).contains(&coverage(6)));
}

#[test]
fn a_subpixel_contact_between_loops_does_not_close_the_gap() {
    let mut image = Raster::default();
    image.reset_text(40., 32.).unwrap();
    image
        .paint_argb(|dc| {
            // The quarter-pixel overlap crosses the gap between the two lobes.
            dc.rectangle(2., 2., 36., 14.25);
            dc.rectangle(10., 16., 20., 14.);
            dc.set_source_rgb(1., 0., 0.);
            inset_glyph(dc, 4.5)
        })
        .unwrap();
    let fill = |y: usize| {
        u32::from_ne_bytes(image.pixels.as_chunks::<4>().0[y * 40 + 20]).to_be_bytes()[1]
    };
    assert_eq!(fill(9), 255);
    assert_eq!(fill(16), 0);
    assert_eq!(fill(23), 255);
}
