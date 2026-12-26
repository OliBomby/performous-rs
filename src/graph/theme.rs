//! Text templates use the first style, x and y attributes independently.
//! They can belong to different text nodes in the same SVG.
use super::{
    color, font,
    types::{Align, Font, Origin, TextTheme},
};
use crate::number::{integer, number, numeric_prefix};

const SVG: &str = "http://www.w3.org/2000/svg";

impl Default for TextTheme {
    fn default() -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            x: 0.0,
            y: 0.0,
            font_size: 16.0,
            font_family: String::new(),
            font_weight: String::new(),
            font_style: String::new(),
            anchor: String::new(),
            stroke_width: 0.0,
            miter_limit: 1.0,
            join: String::new(),
            cap: String::new(),
            fill: [1.0; 4],
            stroke: [1.0; 4],
            unknown_colors: Vec::new(),
        }
    }
}

fn css_float(value: &str) -> f32 {
    numeric_prefix(value, true)
        .and_then(|v| v.parse().ok())
        .filter(|v: &f32| v.is_finite())
        .unwrap_or_default()
}

// The adapter checks these numeric values against the Cairo enums.
fn stroke_option(value: &str, alternative: &str) -> u8 {
    let uppercase = || value.chars().flat_map(char::to_uppercase);
    if uppercase().eq("ROUND".chars()) {
        1
    } else if uppercase().eq(alternative.chars()) {
        2
    } else {
        0
    }
}

impl TextTheme {
    pub fn origin(&self) -> Origin {
        // The SVG anchor and the Pango paragraph alignment are distinct.
        // Pango also accepts "center", which leaves the SVG origin as-is.
        let align = match self.anchor.as_str() {
            "start" => Align::Left,
            "middle" => Align::Center,
            "end" => Align::Right,
            _ => Align::AsIs,
        };
        Origin {
            x: -0.5 + self.x / self.width,
            y: (self.y - 0.5 * self.height) / self.width,
            align,
        }
    }

    pub fn raster_font(&self, factor: f32) -> Result<Font, String> {
        let mut settings = font(
            &self.anchor,
            &self.font_weight,
            &self.font_style,
            self.font_size,
            self.stroke_width,
            factor,
        )?;
        settings.join = stroke_option(&self.join, "BEVEL");
        settings.cap = stroke_option(&self.cap, "SQUARE");
        Ok(settings)
    }

    fn properties(&mut self, style: &str) {
        // Opacity can change a transparent color, but cannot supply missing paint.
        let mut stroke_none = false;
        for token in style.split(';') {
            let Some((name, value)) = token.split_once(':') else {
                continue;
            };
            let name = name.trim_ascii();
            let word = || value.split_ascii_whitespace().next().unwrap_or_default();
            match name {
                // Fractional font sizes were read with an integer extractor.
                "font-size" => self.font_size = integer(value).unwrap_or_default() as f32,
                "font-family" => self.font_family = value.into(),
                "font-style" => self.font_style = value.into(),
                "font-weight" => self.font_weight = value.into(),
                "text-anchor" => self.anchor = value.into(),
                "stroke-linejoin" => self.join = word().into(),
                "stroke-linecap" => self.cap = word().into(),
                "stroke-width" => self.stroke_width = css_float(value),
                "stroke-miterlimit" => self.miter_limit = css_float(value),
                "fill-opacity" => self.fill[3] = css_float(value),
                "stroke-opacity" if !stroke_none => self.stroke[3] = css_float(value),
                "fill" | "stroke" => {
                    let value = word();
                    let parsed = color(value);
                    if !parsed.known {
                        self.unknown_colors.push(value.into());
                    }
                    // Assignment replaces alpha too, so CSS property order matters.
                    if name == "fill" {
                        self.fill = parsed.channels;
                    } else {
                        stroke_none = value == "none";
                        self.stroke = parsed.channels;
                    }
                }
                _ => {}
            }
        }
    }
}

#[derive(Default)]
struct LatestStyle(Option<(String, TextTheme)>);

impl LatestStyle {
    fn parse(
        &mut self,
        xml: String,
        parse: impl FnOnce(&str) -> Result<TextTheme, String>,
    ) -> Result<TextTheme, String> {
        if let Some((source, style)) = &self.0
            && source == &xml
        {
            return Ok(style.clone());
        }
        let style = parse(&xml)?;
        self.0 = Some((xml, style.clone()));
        Ok(style)
    }
}

// Unselected menu rows and paired counters often share a template. Compare
// the decoded document so edits and theme changes are visible immediately.
pub(super) fn label_style(xml: String) -> Result<TextTheme, String> {
    thread_local! {
        static LAST: std::cell::RefCell<LatestStyle> = const { std::cell::RefCell::new(LatestStyle(None)) };
    }
    LAST.with_borrow_mut(|last| last.parse(xml, text_theme))
}

pub fn text_theme(xml: &str) -> Result<TextTheme, String> {
    let doc = crate::xml::parse(xml, u32::MAX)?;
    let root = doc.root_element();
    let missing = |key: &str| format!("Unable to find text theme info {key}");
    if !root.has_tag_name((SVG, "svg")) {
        return Err(missing("width"));
    }
    let extent = |key: &str| number::<f32>(root.attribute(key).ok_or_else(|| missing(key))?);
    let attr = |key: &str| {
        root.descendants()
            .filter(|n| n.has_tag_name((SVG, "text")))
            .find_map(|n| n.attribute(key))
            .ok_or_else(|| missing(key))
    };
    let mut theme = TextTheme {
        width: extent("width")?,
        height: extent("height")?,
        ..Default::default()
    };
    theme.properties(attr("style")?);
    theme.x = number(attr("x")?)?;
    theme.y = number(attr("y")?)?;
    Ok(theme)
}

use super::types::{TextPart, TextSize};

/// Overwrite measured glyph extents with the quads to draw. Advancing by
/// the unzoomed width keeps later syllables in place during a highlight.
pub fn text_layout(parts: &mut [TextPart], left: f32, alignment: u8, lyrics: bool, target_width: f32) -> TextSize {
    if lyrics {
        return lyric_layout(parts, &[], left, alignment, target_width, 1.);
    }
    let mut total = 0.0;
    let mut tallest = 0.0_f32;
    for part in parts.iter() {
        total += part.width;
        tallest = tallest.max(part.height);
    }
    if total <= 0.0 || tallest <= 0.0 || target_width <= 0.0 {
        parts.fill(TextPart::default());
        return TextSize::default();
    }
    let mut width = (total / target_width).min(0.96);
    let mut x = match alignment {
        2 => left - 0.5 * width,
        3 => left - width,
        _ => left,
    };
    if x + width > 0.48 {
        width = 0.48 - x;
    }
    let height = width / (total / tallest);
    for part in parts {
        let factor = part.factor;
        if factor <= 0.0 || part.width == 0.0 || height == 0.0 {
            part.width = 0.0;
            part.height = 0.0;
            part.center = x;
            continue;
        }
        // Keep the f32 order of the fixed-height and fixed-width projections.
        let scaled = part.width * width / total * factor;
        let aspect = scaled / (height * factor);
        part.width = height * aspect;
        part.height = height;
        part.center = x + 0.5 * part.width;
        if factor > 1.0 {
            part.width *= factor;
            part.height = part.width / aspect;
        }
        x += scaled / factor;
    }
    TextSize { width, height }
}

pub(super) const LYRIC_WIDTH: f32 = 1366.;

/// Track the unzoomed span and the space needed for any syllable to zoom.
/// A candidate row can start anywhere in the shaped phrase, even in RTL text.
pub(super) struct LyricBounds {
    start: f32,
    end: f32,
    left: f32,
    right: f32,
}

impl LyricBounds {
    pub(super) fn new(x: f32) -> Self {
        Self {
            start: x,
            end: x,
            left: x,
            right: x,
        }
    }

    pub(super) fn include(&mut self, x: f32, width: f32) {
        self.start = self.start.min(x);
        self.end = self.end.max(x + width);
        let center = x + 0.5 * width;
        let radius = 0.5 * width * super::lyrics::MAX_ZOOM as f32;
        self.left = self.left.min(center - radius);
        self.right = self.right.max(center + radius);
    }

    // Return the anchor in text coordinates and the largest allowed scale.
    pub(super) fn fit(&self, alignment: u8, anchor: f32) -> (f32, f32) {
        let (offset, available) = match alignment {
            2 => ((self.start + self.end) * 0.5, 0.48 - anchor.abs()),
            3 => (self.right, 0.48 + anchor),
            _ => (self.left, 0.48 - anchor),
        };
        let reach = (offset - self.left).max(self.right - offset);
        (offset, available.max(0.0) / reach)
    }
}

/// Position the unhighlighted line first. Zoom changes the size of a syllable
/// around its own center, never the positions of its neighbors.
pub(super) fn lyric_layout(
    parts: &mut [TextPart],
    origins: &[f32],
    anchor: f32,
    alignment: u8,
    target_width: f32,
    available_width: f32,
) -> TextSize {
    let mut bounds = LyricBounds::new(0.);
    let mut height = 0.0_f32;
    for (i, part) in parts.iter_mut().enumerate() {
        if part.width <= 0.0 || part.factor <= 0.0 {
            *part = TextPart::default();
            continue;
        }
        let x = origins.get(i).copied().unwrap_or(bounds.end);
        part.center = x + 0.5 * part.width;
        bounds.include(x, part.width);
        height = height.max(part.height);
    }
    let width = bounds.end;
    if width <= 0.0 || height <= 0.0 || target_width <= 0.0 {
        parts.fill(TextPart::default());
        return TextSize::default();
    }
    let (offset, max_scale) = bounds.fit(alignment, anchor);
    let scale = (1.0 / target_width).min(max_scale * available_width);
    for part in parts {
        part.center = anchor + (part.center - offset) * scale;
        let zoom = part.factor.max(1.0) * scale;
        part.width *= zoom;
        part.height *= zoom;
    }
    TextSize {
        width: width * scale,
        height: height * scale,
    }
}

pub(crate) fn load_fonts(settings: &crate::settings::Registry) -> super::AssetResult<()> {
    register_fonts(settings)?;
    super::raster::select_font_map();
    Ok(())
}

/// Register files in theme search order. A rejected file is diagnostic only.
/// Keep native path bytes all the way through Fontconfig and the startup log.
pub(crate) fn register_fonts(settings: &crate::settings::Registry) -> super::AssetResult<()> {
    use super::fontconfig::Config;
    use crate::{
        assets,
        logging::{
            record,
            types::{Level, System},
        },
    };
    let mut db = Config::load().ok_or("Could not build font database.")?;
    let info = |text: &[u8]| record(System::Text, Level::Info, text);
    let theme = settings.setting("game/theme");
    let theme = theme.get();
    for font in assets::installation()?.files(theme.enum_name(), b"fonts")? {
        let mut line = b"Loading font=".to_vec();
        line.extend(assets::locations().label(&font)?);
        let file = assets::graphics_file(font.bytes)?;
        let added = db.add_font(&file);
        line.extend_from_slice(if added { b" : OK)" } else { b" : Error)" });
        info(&line);
    }
    if !db.build_fonts() {
        return Err("Could not build font database.".into());
    }
    db.use_fonts();
    Ok(())
}

#[test]
fn consecutive_option_styles_follow_the_exact_svg_and_retry_errors() {
    let mut latest = LatestStyle::default();
    let source = include_str!("../../data/themes/default/mainmenu_option.svg");
    let mut calls = 0;
    for _ in 0..24 {
        let mut style = latest
            .parse(source.into(), |xml| {
                calls += 1;
                text_theme(xml)
            })
            .unwrap();
        assert!(!style.font_family.is_empty());
        style.font_family.clear();
    }
    assert_eq!(calls, 1);
    let other = include_str!("../../data/themes/default/sing_score_text.svg");
    assert!(latest.parse(other.into(), |_| Err("retry".into())).is_err());
    let replaced = latest.parse(other.into(), text_theme).unwrap();
    assert_eq!(replaced.x, text_theme(other).unwrap().x);
}
