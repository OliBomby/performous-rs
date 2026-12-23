//! Text measurements use Pango's pixel extents before the texture is scaled
//! back down to screen units. Tab positions are integer pixel coordinates.
use super::theme::{LYRIC_WIDTH, LyricBounds};
use super::types::{
    Align, Cell, Font, Glyph, Ink, Raster, TabStops, TextRun, TextSize, TextTheme, VocalLine,
};
use std::ops::Range;

pub fn font(
    anchor: &str,
    weight: &str,
    style: &str,
    size: f32,
    stroke: f32,
    factor: f32,
) -> Result<Font, String> {
    let alignment = match anchor {
        "start" => 0,
        "center" | "middle" => 1,
        "end" => 2,
        _ => return Err(format!("Unknown font alignment '{anchor}'")),
    };
    let weight = match weight {
        "normal" => 400,
        "bold" => 700,
        "bolder" => 800,
        _ => return Err(format!("Unknown font weight '{weight}'")),
    };
    let style = match style {
        "normal" => 0,
        "oblique" => 1,
        "italic" => 2,
        _ => return Err(format!("Unknown font style '{style}'")),
    };
    Font {
        alignment,
        weight,
        style,
        ..Font::default()
    }
    .scaled(size, stroke, factor)
}

impl Font {
    // Keep the theme's exterior stroke. Cap the inner half using a
    // stroke of 1/32 em on small labels, rising to 3/40 em at 40 px.
    // Work in theme units so changing text quality doesn't change the weight.
    pub(super) fn fill_inset(self) -> f32 {
        let size = self.absolute_size / (pangocairo::pango::SCALE as f32 * self.scale);
        let ratio = (0.075 * size / 40.).clamp(1. / 32., 0.075);
        0.5 * self.border.min(size * ratio * self.scale)
    }

    fn scaled(self, size: f32, stroke: f32, factor: f32) -> Result<Self, String> {
        let scale = factor * 2.0;
        let absolute_size = size * 1024.0 * scale;
        let border = stroke * scale;
        if !scale.is_finite() || scale <= 0.0 || !absolute_size.is_finite() || !border.is_finite() {
            return Err("Invalid text scale".into());
        }
        Ok(Self {
            scale,
            absolute_size,
            border,
            ..self
        })
    }
}

// Empty fields have never advanced the column number. A line with no
// tabs still counts against the 32-line measurement limit.
fn fields(text: &[u8], sep: u8) -> impl Iterator<Item = (usize, &[u8])> {
    let mut offset = 0;
    text.split(move |&b| b == sep)
        .map(move |part| {
            let start = offset;
            offset += part.len() + 1;
            (start, part)
        })
        .filter(|(_, part)| !part.is_empty())
        .take(32)
}

fn table_cells(text: &[u8]) -> impl Iterator<Item = Cell> + '_ {
    fields(text, b'\n')
        .filter(|(_, line)| line.contains(&b'\t'))
        .flat_map(|(offset, line)| {
            fields(line, b'\t')
                .enumerate()
                .map(move |(column, (start, part))| Cell {
                    start: offset + start,
                    len: part.len(),
                    column,
                    width: 0.0,
                })
        })
}

pub fn cells(text: &[u8]) -> Vec<Cell> {
    table_cells(text).collect()
}

#[derive(Default)]
struct ColumnWidths {
    widths: [f32; 32],
    count: usize,
}

impl ColumnWidths {
    fn include(&mut self, column: usize, scaled: f32) {
        if let Some(width) = self.widths.get_mut(column) {
            *width = width.max(scaled);
            self.count = self.count.max(column + 1);
        }
    }

    fn stops(self, spacer: f32) -> TabStops {
        let mut tabs = TabStops {
            count: self.count,
            ..TabStops::default()
        };
        let mut position = 0.0;
        for (slot, width) in tabs.positions.iter_mut().zip(self.widths).take(self.count) {
            position += width + spacer;
            *slot = (position + 0.5) as i32;
        }
        tabs
    }
}

pub fn tab_stops(cells: &[Cell], scale: f32, spacer: f32) -> TabStops {
    let mut columns = ColumnWidths::default();
    for cell in cells {
        columns.include(cell.column, scale * cell.width);
    }
    columns.stops(spacer)
}

pub(super) use super::raster::TextLayout;

impl TextTheme {
    fn ink(&self, font: Font) -> Ink {
        Ink {
            fill: self.fill,
            stroke: self.stroke,
            inset: 0.5 * font.border,
            border: font.border,
            miter_limit: self.miter_limit,
            join: font.join,
            cap: font.cap,
            fill_enabled: self.fill[3] > 0.,
            stroke_enabled: self.stroke[3] > 0.,
        }
    }
}

// Labels keep only the raster settings. A changing label can reuse them
// across frames even when its Pango layout or uploaded image changes.
pub(super) struct LabelStyle {
    pub(super) font: Font,
    pub(super) ink: Ink,
    family: String,
    size: f32,
    stroke_width: f32,
}

impl LabelStyle {
    pub(super) fn new(mut theme: TextTheme, factor: f32) -> Result<Self, String> {
        let font = theme.raster_font(factor)?;
        let ink = theme.ink(font);
        // The native renderer used c_str(), up to the first zero byte.
        if let Some(end) = theme.font_family.find('\0') {
            theme.font_family.truncate(end);
        }
        Ok(Self {
            font,
            ink,
            family: theme.font_family,
            size: theme.font_size,
            stroke_width: theme.stroke_width,
        })
    }

    pub(super) fn same_font(&self, other: &Self) -> bool {
        self.font == other.font && self.family == other.family
    }

    fn measurement_font(&self) -> Result<Font, String> {
        // Column measurement applies the quality multiplier twice.
        self.font
            .scaled(self.size, self.stroke_width, self.font.scale)
    }

    pub(super) fn phrase(&self, layout: Option<TextLayout>) -> super::AssetResult<Phrase<'_>> {
        Ok(Phrase {
            style: self,
            layout: layout.unwrap_or_else(|| TextLayout::new(&self.font, &self.family)),
            measurement: None,
            bitmap: Raster::default(),
        })
    }
}

/// Each phrase owns a configured drawing layout and, only for tabbed
/// text, an independent layout for measuring the columns.
pub(super) struct Phrase<'a> {
    style: &'a LabelStyle,
    layout: TextLayout,
    measurement: Option<TextLayout>,
    bitmap: Raster,
}

pub(super) struct LyricMetrics {
    start: usize,
    align: Align,
    glyphs: Vec<Glyph>,
    origins: Vec<f32>,
}

impl LyricMetrics {
    pub(super) fn width(&self, span: Range<usize>) -> f64 {
        let range = span.start - self.start..span.end - self.start;
        let mut bounds = LyricBounds::new(self.origins[range.start]);
        for (&x, glyph) in self.origins[range.clone()].iter().zip(&self.glyphs[range]) {
            if glyph.width > 0. {
                bounds.include(x, glyph.width);
            }
        }
        let (_, scale) = bounds.fit(self.align as u8, 0.);
        f64::from((1. / LYRIC_WIDTH) / scale)
    }
}

impl Phrase<'_> {
    /// Shape the phrase once, without rasterizing or uploading candidate rows.
    pub(super) fn lyric_metrics(
        &self,
        track: &VocalLine,
        row: Range<usize>,
        align: Align,
    ) -> super::AssetResult<LyricMetrics> {
        let font = self.style.font;
        let mut run = TextRun::default();
        for index in row.clone() {
            let bytes = track.syllable(index).as_bytes();
            run.bytes.extend_from_slice(bytes);
            let width = if bytes.is_empty() {
                0.
            } else {
                (self.layout.lyric_extents(bytes, &font)?.width + font.border) / font.scale
            };
            run.glyphs.push(Glyph {
                end: run.bytes.len(),
                width,
                ..Default::default()
            });
        }
        let mut origins = Vec::new();
        self.lyric_origins(&run, &mut origins)?;
        Ok(LyricMetrics {
            start: row.start,
            align,
            glyphs: run.glyphs,
            origins,
        })
    }

    /// Measure the joined text, so a note boundary neither adds another
    /// stroke width nor interrupts kerning. Keep the padded textures intact.
    pub(super) fn lyric_origins(
        &self,
        run: &TextRun,
        origins: &mut Vec<f32>,
    ) -> super::AssetResult<()> {
        let font = self.style.font;
        origins.clear();
        let single_line = !run
            .bytes
            .iter()
            .any(|b| matches!(b, b'\n' | b'\r' | b'\t' | 0));
        if single_line {
            self.layout.lyric_extents(&run.bytes, &font)?;
        }
        let mut start = 0;
        let mut x = 0.;
        for glyph in &run.glyphs {
            if single_line
                && start != glyph.end
                && let Some(left) = self.layout.range_left(start, glyph.end)
            {
                x = left / font.scale;
            }
            origins.push(x);
            x += (glyph.width - font.border / font.scale).max(0.);
            start = glyph.end;
        }
        Ok(())
    }

    pub(super) fn into_layout(self) -> TextLayout {
        self.layout
    }

    pub(super) fn rasterize(
        &mut self,
        bytes: &[u8],
        lyrics: bool,
    ) -> super::AssetResult<(TextSize, &Raster)> {
        let layout = &self.layout;
        let style = self.style;
        let font = style.font;
        let tabbed = bytes.contains(&b'\t');
        if tabbed {
            let measurement = style.measurement_font()?;
            let measure = self
                .measurement
                .get_or_insert_with(|| TextLayout::new(&measurement, &style.family));
            let stops = measure_tabs(bytes, font.scale, |field| {
                measure
                    .extents(field)
                    .map(|size| (size.width + measurement.border) / measurement.scale)
            })?;
            layout.tabs(&stops.positions[..stops.count]);
        }
        let pixels = if lyrics {
            layout.lyric_extents(bytes, &font)?
        } else {
            layout.extents(bytes)?
        };
        let width = pixels.width + font.border;
        let height = pixels.height + font.border;
        let [pad_x, pad_y] = layout.padding(&style.ink);
        self.bitmap.reset_text(
            (width + 2. * pad_x).ceil().into(),
            (height + 2. * pad_y).ceil().into(),
        )?;
        let padding = [
            (self.bitmap.width as f32 - width) / 2.,
            (self.bitmap.height as f32 - height) / 2.,
        ];
        layout.paint(&style.ink, &mut self.bitmap, padding, font.fill_inset())?;
        // draw_simple fits an unpadded label into the caller's rectangle.
        if width > 0. && height > 0. {
            self.bitmap.aspect = width / height;
        }
        if !lyrics {
            style.ink.colorize(&mut self.bitmap);
        }
        if tabbed {
            layout.clear_tabs();
        }
        let size = TextSize {
            width: width / font.scale,
            height: height / font.scale,
        };
        Ok((size, &self.bitmap))
    }
}

fn measure_tabs<E>(
    text: &[u8],
    scale: f32,
    mut width: impl FnMut(&[u8]) -> Result<f32, E>,
) -> Result<TabStops, E> {
    let mut columns = ColumnWidths::default();
    for cell in table_cells(text) {
        columns.include(
            cell.column,
            scale * width(&text[cell.start..cell.start + cell.len])?,
        );
    }
    Ok(columns.stops(width(b"WWWW")?))
}

#[cfg(test)]
#[test]
fn glyph_ink_keeps_subpixel_margins_and_independent_fill_and_outline() {
    let mut theme = TextTheme {
        fill: [1., 0., 0., 0.],
        stroke: [0., 0., 1., 0.25],
        miter_limit: 2.,
        ..TextTheme::default()
    };
    let font = Font {
        border: 3.5,
        join: 1,
        cap: 2,
        ..Font::default()
    };
    let ink = theme.ink(font);
    assert_eq!(ink.inset, 1.75);
    assert!(!ink.fill_enabled);
    assert!(ink.stroke_enabled);
    assert_eq!(ink.stroke, theme.stroke);
    assert_eq!((ink.join, ink.cap, ink.miter_limit), (1, 2, 2.));
    theme.fill[3] = 0.2;
    theme.stroke[3] = 0.;
    let ink = theme.ink(font);
    assert!(ink.fill_enabled);
    assert!(!ink.stroke_enabled);
}

#[cfg(test)]
#[test]
fn tab_measurement_preserves_raw_fields_and_measures_one_spacer() {
    let mut calls = Vec::new();
    let stops = measure_tabs(b"skip\na\t\txyz\n\xffz\tb", 2., |bytes| {
        calls.push(bytes.to_vec());
        Ok::<_, ()>(bytes.len() as f32)
    })
    .unwrap();
    assert_eq!(calls, [b"a".as_slice(), b"xyz", b"\xffz", b"b", b"WWWW"]);
    assert_eq!(stops.count, 2);
    assert_eq!(&stops.positions[..2], &[8, 18]);
}

#[test]
fn lyric_positions_use_the_joined_text_with_only_one_outline() {
    let theme = crate::graph::text_theme(include_str!(
        "../../data/themes/default/sing_lyricscurrent.svg"
    ))
    .unwrap();
    let style = LabelStyle::new(theme, 1.5).unwrap();
    let mut phrase = style.phrase(None).unwrap();
    for words in [
        ["bright", "ly"],
        ["dé", "jà"],
        ["one ", "more"],
        ["one", " more"],
    ] {
        let mut run = TextRun::default();
        for word in words {
            run.bytes.extend_from_slice(word.as_bytes());
            let (size, _) = phrase.rasterize(word.as_bytes(), true).unwrap();
            run.glyphs.push(Glyph {
                end: run.bytes.len(),
                width: size.width,
                height: size.height,
                factor: 1.,
            });
        }
        let (whole, _) = phrase.rasterize(&run.bytes, true).unwrap();
        let mut origins = Vec::new();
        phrase.lyric_origins(&run, &mut origins).unwrap();
        assert_eq!(origins[0], 0.);
        assert!((origins[1] + run.glyphs[1].width - whole.width).abs() < 0.001);
        let size = super::theme::lyric_layout(run.measured_parts(), &origins, 0., 2, 1366.);
        assert!((size.width * 1366. - whole.width).abs() < 0.001);
    }
}

#[test]
fn label_style_preserves_family_bytes_and_tab_measurement_scale() {
    let mut theme =
        crate::graph::text_theme(include_str!("../../data/themes/default/score_txt.svg")).unwrap();
    theme.font_family = "歌 Sans\0ignored".into();
    let expected = theme.raster_font(2.5).unwrap();
    let style = LabelStyle::new(theme, 1.25).unwrap();
    assert_eq!(style.family, "歌 Sans");
    let measured = style.measurement_font().unwrap();
    assert_eq!(measured.scale, expected.scale);
    assert_eq!(measured.absolute_size, expected.absolute_size);
    assert_eq!(measured.border, expected.border);
    assert_eq!(measured.weight, expected.weight);
    assert_eq!(style.ink.border, style.font.border);
}

#[test]
fn tab_measurement_caps_rows_and_columns_before_measuring() {
    let line = "x\t".repeat(33);
    let text = format!("heading\n{}\nignored\trow", format!("{line}\n").repeat(32));
    let mut measured = 0;
    let stops = measure_tabs(text.as_bytes(), 1.25, |field| {
        measured += 1;
        Ok::<_, ()>(field.len() as f32)
    })
    .unwrap();
    assert_eq!(measured, 31 * 32 + 1);
    assert_eq!(stops.count, 32);
    assert_eq!(stops.positions[31], 168);
}

#[test]
fn fill_inset_scales_with_font_size_without_thickening_fine_strokes() {
    for lod in [0.5, 1., 1.5, 2.5, 6.] {
        for (size, stroke, expected) in [
            (10., 0.798, 0.15625),
            (14., 1.2, 0.21875),
            (16., 1., 0.25),
            (24., 2., 0.54),
            (30., 0.966, 0.483),
            (40., 3., 1.5),
            (70., 2., 1.),
            (70., 8., 2.625),
            (16., 0., 0.),
        ] {
            let font = Font::default().scaled(size, stroke, lod).unwrap();
            assert!((font.fill_inset() / font.scale - expected).abs() < 1e-5);
            assert_eq!(font.border, stroke * font.scale);
        }
    }
}

#[test]
fn label_color_uses_disjoint_premultiplied_fill_and_outline_coverage() {
    let theme = TextTheme {
        fill: [1., 0., 0., 0.5],
        stroke: [0., 0., 1., 0.25],
        ..TextTheme::default()
    };
    let mut image = Raster::default();
    image.reset_text(1., 1.).unwrap();
    // Of 192 covered units, 64 belong to the fill and 128 to the stroke.
    image.pixels.copy_from_slice(&0xc0400000_u32.to_ne_bytes());
    theme.ink(Font::default()).colorize(&mut image);
    assert_eq!(image.pixels, 0x40200020_u32.to_ne_bytes());
}

#[test]
fn labels_use_the_same_silhouette_and_fill_as_lyrics() {
    for lod in [1., 1.5] {
        let theme = crate::graph::text_theme(include_str!(
            "../../data/themes/default/sing_lyricscurrent.svg"
        ))
        .unwrap();
        let style = LabelStyle::new(theme, lod).unwrap();
        let mut phrase = style.phrase(None).unwrap();
        for word in ["H", "Perform", "↔", "g"] {
            let (_, image) = phrase.rasterize(word.as_bytes(), true).unwrap();
            let masks = image.pixels.clone();
            let (_, label) = phrase.rasterize(word.as_bytes(), false).unwrap();
            assert_eq!(masks.len(), label.pixels.len());
            if word == "H" {
                assert!(
                    masks
                        .as_chunks::<4>()
                        .0
                        .contains(&0xffff0000u32.to_ne_bytes())
                );
                assert!(
                    masks
                        .as_chunks::<4>()
                        .0
                        .contains(&0xff000000u32.to_ne_bytes())
                );
            }
            // The theme has opaque white fill and black outline.
            for (&mask, &pixel) in masks
                .as_chunks::<4>()
                .0
                .iter()
                .zip(label.pixels.as_chunks::<4>().0)
            {
                let [alpha, fill, _, _] = u32::from_ne_bytes(mask).to_be_bytes();
                assert_eq!(
                    u32::from_ne_bytes(pixel).to_be_bytes(),
                    [alpha, fill, fill, fill]
                );
            }
        }
    }
}

#[test]
fn overhanging_ink_has_clear_margins_without_changing_label_or_lyric_size() {
    let theme = crate::graph::text_theme(include_str!(
        "../../data/themes/default/sing_lyricscurrent.svg"
    ))
    .unwrap();
    let style = LabelStyle::new(theme, 1.5).unwrap();
    let font = style.font;
    let mut phrase = style.phrase(None).unwrap();
    for word in ["g", "thing", "m", "Ág", "A\u{0302}\u{0301}\nMg"] {
        let logical = phrase.layout.extents(word.as_bytes()).unwrap();
        for lyrics in [false, true] {
            let (size, image) = phrase.rasterize(word.as_bytes(), lyrics).unwrap();
            assert_eq!(size.width, (logical.width + font.border) / font.scale);
            assert_eq!(size.height, (logical.height + font.border) / font.scale);
            assert!((image.aspect - size.width / size.height).abs() < 1e-5);
            let stride = image.width as usize * 4;
            assert!(image.pixels[..stride].iter().all(|&b| b == 0));
            assert!(
                image.pixels[image.pixels.len() - stride..]
                    .iter()
                    .all(|&b| b == 0)
            );
            for row in image.pixels.chunks_exact(stride) {
                assert_eq!(row[..4], [0; 4]);
                assert_eq!(row[stride - 4..], [0; 4]);
            }
        }
    }
}
