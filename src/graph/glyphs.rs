//! Texture reuse across labels, sung phrases and highlight-only updates.
use super::lyrics::MAX_ZOOM;
use super::text::{LabelStyle, TextLayout};
use super::types::{
    Align, DrawState, Glyph, Layout, Line, LyricColors, Painter, SingTheme, TextPart, TextRun,
    TextSize, TextTheme, Texture, VocalLine,
};
use crate::textures::{
    layout, rectangle,
    types::{Blend, Quad, Storage, Uv, Vertex},
};
use std::{collections::BTreeMap, ops::Range};

/// Each screen retains unselected labels until its theme is dropped.
/// The animated selection uses a separate texture and style.
pub struct MenuLabels {
    instrument: bool,
    labels: BTreeMap<Vec<u8>, Box<Text>>,
}

pub(crate) fn menu_labels(instrument: bool) -> Box<MenuLabels> {
    Box::new(MenuLabels {
        instrument,
        labels: BTreeMap::new(),
    })
}

impl MenuLabels {
    fn get<E>(
        &mut self,
        bytes: &[u8],
        load: impl FnOnce(bool) -> Result<Box<Text>, E>,
    ) -> Result<&mut Text, E> {
        if !self.labels.contains_key(bytes) {
            self.labels.insert(bytes.to_vec(), load(self.instrument)?);
        }
        Ok(self.labels.get_mut(bytes).expect("label was inserted"))
    }

    pub(crate) fn draw_option(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        bytes: &[u8],
        area: &Layout,
        height: f32,
    ) -> Result<f32, String> {
        let label = self.option(painter, bytes)?;
        Ok(label.label(painter, window, bytes, area, height)?.width)
    }

    pub(crate) fn option(&mut self, painter: &Painter, bytes: &[u8]) -> Result<&mut Text, String> {
        self.get(bytes, |instrument| {
            let file = if instrument {
                "instrumentmenu_option.svg"
            } else {
                "mainmenu_option.svg"
            };
            let factor = painter.text_lod().map_err(|e| e.to_string())?;
            Ok::<_, String>(text(
                painter.style(file).map_err(|e| e.to_string())?,
                factor,
            ))
        })
    }
}

struct SyllableImage<T> {
    image: T,
    size: TextSize,
    used: bool,
}

// The current and upcoming lines have different fonts and ink. Keep a
// separate set per visible singer on each of those two Text objects.
type Syllables<T> = BTreeMap<Vec<u8>, SyllableImage<T>>;

#[derive(Default)]
struct LyricVoice {
    syllables: Syllables<std::rc::Rc<Texture>>,
    row: Option<Range<usize>>,
    origins: Vec<f32>,
}

pub struct Text {
    style: Result<LabelStyle, String>,
    align: Align,
    colors: LyricColors,
    area: Layout,
    run: TextRun,
    images: Vec<std::rc::Rc<Texture>>,
    voices: Vec<LyricVoice>,
    label_layout: Option<TextLayout>,
    vertices: Vec<Vertex>,
}

pub fn text(style: TextTheme, factor: f32) -> Box<Text> {
    let origin = style.origin();
    let mut area = layout(0.);
    area.stretch(0., 0.).centered(origin.x, origin.y);
    let mut colors = LyricColors {
        fill: style.fill,
        stroke: style.stroke,
        new_fill: [1.; 4],
        new_stroke: [1.; 4],
    };
    colors.premultiply();
    Box::new(Text {
        style: LabelStyle::new(style, factor),
        align: origin.align,
        colors,
        area,
        run: TextRun::default(),
        images: Vec::new(),
        voices: Vec::new(),
        label_layout: None,
        vertices: Vec::new(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LyricLayer {
    Shadow,
    Outline,
    Fill,
}

fn bounds(part: &TextPart, y: f32) -> Layout {
    rectangle(part.center, y, part.width, part.height)
}

fn quads(
    out: &mut Vec<Vertex>,
    parts: &[TextPart],
    y: f32,
    first_lift: f32,
    height: f32,
    layer: LyricLayer,
) {
    out.clear();
    out.reserve(4 * parts.len());
    for (i, part) in parts.iter().enumerate() {
        // In lyric mode core.frag uses the first two vertex color channels
        // to select the mask and palette for each occurrence of a syllable.
        let fill = f32::from(layer == LyricLayer::Fill);
        let active = f32::from(part.factor > 1.);
        let center_y = if i == 0 { y - first_lift } else { y };
        let mut quad = bounds(part, center_y).quad(height, Uv::FULL, false, &[]);
        for vertex in &mut quad.vertices {
            vertex.color = [fill, active, 0., 1.];
        }
        out.extend(quad.vertices);
    }
}

// Keep the shadow stable while individual syllables zoom in and out.
fn row_edges(parts: &[TextPart]) -> Option<(f32, f32)> {
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for part in parts.iter().filter(|part| part.width > 0.) {
        let radius = 0.5 * part.width / part.factor.max(1.) * MAX_ZOOM as f32;
        left = left.min(part.center - radius);
        right = right.max(part.center + radius);
    }
    (right > left).then_some((left, right))
}

fn shadow_quad<'a>(rows: impl IntoIterator<Item = (&'a [TextPart], f32, f32)>) -> Option<Quad> {
    // Each row has its own rectangle. Half the widest row spacing is
    // 0.03, so even duet rectangles overlap before the edges soften.
    const HALF_HEIGHT: f32 = 0.031;
    const PAD_X: f32 = 0.018;
    const BLUR_X: f32 = 0.042;
    const BLUR_Y: f32 = 0.027;
    let mut rows = rows.into_iter().filter_map(|(parts, y, alpha)| {
        let (left, right) = row_edges(parts)?;
        Some((left - PAD_X, right + PAD_X, y, alpha))
    });
    let (left, right, y, alpha) = rows.next()?;
    let (next_left, next_right, next_y, next_alpha) = rows.next().unwrap_or((left, right, y, 0.));

    // The entire draw is already faded by the current line's alpha.
    let fade = (next_alpha / alpha.max(f32::EPSILON)).clamp(0., 1.);
    let mut quad = crate::textures::solid(
        left.min(next_left) - BLUR_X,
        y - HALF_HEIGHT - BLUR_Y,
        right.max(next_right) + BLUR_X,
        next_y + HALF_HEIGHT + BLUR_Y,
    );
    for vertex in &mut quad.vertices {
        // Interpolate signed distances in blur radii. core.frag combines
        // the masks in one pass so their shared area is shaded only once.
        let [x, py, _] = vertex.position;
        vertex.color = [left, right, next_left, next_right].map(|edge| (edge - x) / BLUR_X);
        vertex.uv = [(py - y) / BLUR_Y, (py - next_y) / BLUR_Y];
        vertex.normal = [HALF_HEIGHT / BLUR_Y, fade, 0.86];
    }
    Some(quad)
}

// Finish each layer across the row before starting the next, so a shadow
// never covers a neighboring syllable. Restore the shader even on failure.
fn paint_lyrics<T, E>(
    target: &mut T,
    colors: &LyricColors,
    shadow: bool,
    set: impl Fn(&mut T, &LyricColors),
    mut draw: impl FnMut(&mut T, LyricLayer) -> Result<(), E>,
) -> Result<(), E> {
    set(target, colors);
    let result = shadow
        .then_some(LyricLayer::Shadow)
        .into_iter()
        .chain([LyricLayer::Outline, LyricLayer::Fill])
        .try_for_each(|layer| draw(target, layer));
    set(target, &crate::display::no_highlight());
    result
}

// Only single labels own an unshared texture. Lyric runs can contain
// several handles to the same image, including after a partial upload.
fn take_label<T>(run: &TextRun, images: &mut Vec<T>, changed: bool) -> Option<T> {
    if changed && !run.lyrics && run.glyphs.len() == 1 && images.len() == 1 {
        images.pop()
    } else {
        None
    }
}

fn rebuild<T: Clone, E>(
    run: &mut TextRun,
    images: &mut Vec<T>,
    changed: bool,
    cache: &mut Syllables<T>,
    mut render: impl FnMut(&[u8]) -> Result<(T, TextSize), E>,
) -> Result<bool, E> {
    // An interrupted rasterization leaves a shorter vector. Retry the
    // entire phrase even when the next call supplies the same bytes.
    if !changed && !run.retry_upload && images.len() == run.glyphs.len() {
        return Ok(false);
    }
    images.clear();
    images.reserve(run.glyphs.len());
    let mut start = 0;
    for glyph in &mut run.glyphs {
        let bytes = &run.bytes[start..glyph.end];
        let (image, size) = if let Some(saved) = cache.get_mut(bytes) {
            saved.used = true;
            (saved.image.clone(), saved.size)
        } else {
            let (image, size) = render(bytes).inspect_err(|_| cache.clear())?;
            if run.lyrics {
                cache.insert(
                    bytes.to_vec(),
                    SyllableImage {
                        image: image.clone(),
                        size,
                        used: true,
                    },
                );
            }
            (image, size)
        };
        glyph.width = if run.lyrics && bytes.is_empty() {
            0.
        } else {
            size.width
        };
        glyph.height = size.height;
        images.push(image);
        start = glyph.end;
    }
    // Only the active phrase survives. Zoom and highlights are applied
    // later, independently for each occurrence of a syllable.
    cache.retain(|_, saved| std::mem::take(&mut saved.used));
    Ok(true)
}

fn finish_upload<T>(run: &mut TextRun, cache: &mut Syllables<T>, complete: bool) {
    // A GL error leaves a full vector of handles. Keep those slots
    // valid for this draw, but never treat them as a successful upload.
    run.retry_upload = !complete;
    if !complete {
        cache.clear();
    }
}

// Text is positioned using its logical size. Expand only the final quad
// around that center so padding cannot shift anchors or change spacing.
impl Glyph {
    fn padded_size(&self, storage: &Storage, scale: f32, width: f32, height: f32) -> (f32, f32) {
        if self.width <= 0. || self.height <= 0. {
            return (width, height);
        }
        (
            width * (storage.width as f32 / (self.width * scale)),
            height * (storage.height as f32 / (self.height * scale)),
        )
    }
}

impl Text {
    pub fn area(&mut self) -> &mut Layout {
        &mut self.area
    }
    pub(crate) fn set_align(&mut self, align: Align) {
        self.align = align;
    }
    pub fn highlight(&mut self, style: &TextTheme) {
        let Ok(label) = &self.style else { return };
        self.colors = LyricColors {
            fill: label.ink.fill,
            stroke: label.ink.stroke,
            new_fill: style.fill,
            new_stroke: style.stroke,
        };
        self.colors.premultiply();
    }

    fn upload(
        &mut self,
        painter: &Painter,
        changed: bool,
        voice: Option<usize>,
    ) -> Result<(), String> {
        // A cache hit needs no native layout. Open it on the first miss.
        let mut previous = take_label(&self.run, &mut self.images, changed);
        let dynamic_label = previous.is_some();
        let mut phrase = None;
        let mut label = Syllables::new();
        let cache = if let Some(index) = voice {
            if index >= self.voices.len() {
                self.voices.resize_with(index + 1, LyricVoice::default);
            }
            &mut self.voices[index].syllables
        } else {
            self.voices.clear();
            &mut label
        };
        let mut complete = true;
        let uploaded = rebuild(&mut self.run, &mut self.images, changed, cache, |bytes| {
            let renderer = match &mut phrase {
                Some(renderer) => renderer,
                None => phrase.insert(
                    // Keep the original error timing on the first upload.
                    self.style
                        .as_ref()
                        .map_err(String::clone)?
                        .phrase(self.label_layout.take())
                        .map_err(|e| e.to_string())?,
                ),
            };
            let (size, bitmap) = renderer
                .rasterize(bytes, voice.is_some())
                .map_err(|e| e.to_string())?;
            let image = match previous.take() {
                Some(image) => image,
                None => std::rc::Rc::new(painter.blank_texture()),
            };
            complete &= image.upload(bitmap, true, 0).map_err(|e| e.to_string())?;
            Ok::<_, String>((image, size))
        })?;
        finish_upload(&mut self.run, cache, complete);
        // Reuse the layout to measure the joined lyric line after the last
        // syllable. Static menu labels need no persistent layout.
        if (dynamic_label || voice.is_some())
            && let Some(renderer) = phrase
        {
            self.label_layout = Some(renderer.into_layout());
        }
        // The last part can reuse an earlier image. In that case the
        // scratch bitmap belongs to a different part.
        if uploaded && let Some(image) = self.images.last() {
            self.area = image.storage().area;
        }
        Ok(())
    }

    pub fn prepare(&mut self, painter: &Painter, bytes: &[u8]) -> Result<(), String> {
        let changed = self.run.update_label(bytes);
        self.upload(painter, changed, None)
    }

    fn draw_label(
        &self,
        painter: &Painter,
        window: &mut DrawState,
        area: &Layout,
    ) -> std::io::Result<()> {
        if let (Some(image), Some(glyph), Ok(style)) =
            (self.images.first(), self.run.glyphs.first(), &self.style)
        {
            let (width, height) =
                glyph.padded_size(&image.storage(), style.font.scale, area.width, area.height);
            let quad = rectangle(
                area.center_x(),
                area.center_y(painter.screen_height()),
                width,
                height,
            );
            painter.image_at(window, image, &quad)?;
        }
        Ok(())
    }

    pub(crate) fn draw_simple(
        &self,
        painter: &Painter,
        window: &mut DrawState,
    ) -> std::io::Result<()> {
        self.draw_label(painter, window, &self.area)
    }

    pub(crate) fn label_size(
        &mut self,
        painter: &Painter,
        bytes: &[u8],
    ) -> Result<TextSize, String> {
        self.prepare(painter, bytes)?;
        Ok(self.run.place_text(0., Align::Center as u8, 1366.))
    }

    /// Center the label in a menu slot, shrinking long names to stay inside it.
    pub(crate) fn fitted_label(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        bytes: &[u8],
        slot: &Layout,
    ) -> Result<f32, String> {
        let size = self.label_size(painter, bytes)?;
        if size.width == 0. || size.height == 0. {
            return Ok(0.);
        }
        let scale = (slot.width / size.width)
            .min(slot.height / size.height)
            .min(1.);
        let width = size.width * scale;
        let mut area = layout(0.);
        area.centered(slot.center_x(), slot.center_y(painter.screen_height()))
            .stretch(width, size.height * scale);
        self.draw_label(painter, window, &area)
            .map_err(|e| e.to_string())?;
        Ok(width)
    }

    pub fn label(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        bytes: &[u8],
        area: &Layout,
        height: f32,
    ) -> Result<TextSize, String> {
        self.prepare(painter, bytes)?;
        let size = self.run.place_text(area.left(), self.align as u8, 1366.);
        let part = &self.run.parts[0];
        if part.width != 0. && part.height != 0. {
            self.draw_label(painter, window, &bounds(part, area.top(height)))
                .map_err(|error| error.to_string())?;
        }
        Ok(size)
    }

    fn prepare_line(
        &mut self,
        painter: &Painter,
        track: &VocalLine,
        line: &Line,
        voice: usize,
    ) -> Result<TextSize, String> {
        let changed = self.run.update_lyrics(track, line);
        self.upload(painter, changed, Some(voice))?;
        // Keep positions per singer so alternating duet lines don't re-shape
        // the text every frame. Wrapping can change the end of a row.
        let cached = &mut self.voices[voice];
        let range = line.start..line.start + line.zoom.len();
        if cached.row.as_ref() != Some(&range) {
            let phrase = self
                .style
                .as_ref()
                .map_err(String::clone)?
                .phrase(self.label_layout.take())
                .map_err(|e| e.to_string())?;
            phrase
                .lyric_origins(&self.run, &mut cached.origins)
                .map_err(|e| e.to_string())?;
            self.label_layout = Some(phrase.into_layout());
            cached.row = Some(range);
        }
        let area = line.position();
        let size = super::theme::lyric_layout(
            self.run.measured_parts(),
            &cached.origins,
            area.left(),
            self.align as u8,
            super::theme::LYRIC_WIDTH,
            line.width,
        );
        let style = self.style.as_ref().map_err(String::clone)?;
        // Layout uses advances. Expand the quads only after positioning,
        // so overhanging ink doesn't change spacing or highlight centers.
        for ((part, glyph), image) in self
            .run
            .parts
            .iter_mut()
            .zip(&self.run.glyphs)
            .zip(&self.images)
        {
            (part.width, part.height) =
                glyph.padded_size(&image.storage(), style.font.scale, part.width, part.height);
        }
        Ok(size)
    }

    fn draw_line(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        y: f32,
        first_lift: f32,
        shadow: Option<&Quad>,
    ) -> Result<(), String> {
        let height = painter.screen_height();
        let ink = &self.style.as_ref().map_err(String::clone)?.ink;
        paint_lyrics(
            window,
            &self.colors,
            shadow.is_some(),
            |window, colors| painter.lyric_colors(window.binding.handles.blocks.lyrics, colors),
            |window, layer| {
                match layer {
                    LyricLayer::Shadow => {
                        if let Some(quad) = shadow {
                            painter.blend(window, Blend::Premultiplied);
                            painter
                                .solid_strip(window, &quad.vertices)
                                .map_err(|e| e.to_string())?;
                        }
                        return Ok(());
                    }
                    LyricLayer::Outline if !ink.stroke_enabled || ink.border <= 0. => return Ok(()),
                    LyricLayer::Fill if !ink.fill_enabled => return Ok(()),
                    _ => {}
                }
                quads(
                    &mut self.vertices,
                    &self.run.parts,
                    y,
                    first_lift,
                    height,
                    layer,
                );
                painter.glyph_quads(window, &self.images, &self.vertices)
            },
        )
    }
}

impl SingTheme {
    pub(crate) fn wrap_lyrics(
        &mut self,
        track: &VocalLine,
        row: Range<usize>,
        width: f32,
    ) -> Vec<usize> {
        let width = f64::from(width);
        let measure = |text: &mut Text| {
            let phrase = text
                .style
                .as_ref()
                .ok()?
                .phrase(text.label_layout.take())
                .ok()?;
            let metrics = phrase.lyric_metrics(track, row.clone(), text.align);
            text.label_layout = Some(phrase.into_layout());
            metrics.ok()
        };
        // Both styles must fit. If measurement fails, leave error handling
        // and scaling to the ordinary upload and draw path.
        let current = &mut self.lyrics_now.text;
        let preview = &mut self.lyrics_next.text;
        let Some(now) = measure(current) else {
            return Vec::new();
        };
        if current.align == preview.align
            && let (Ok(a), Ok(b)) = (&current.style, &preview.style)
            && a.same_font(b)
        {
            return super::wrap::breaks(track, row, |span| now.width(span) / width);
        }
        let Some(next) = measure(preview) else {
            return Vec::new();
        };
        super::wrap::breaks(track, row, |span| {
            now.width(span.clone()).max(next.width(span)) / width
        })
    }

    pub(crate) fn draw_lyrics(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        track: &VocalLine,
        lines: &[Line],
        voice: usize,
        shadow: bool,
    ) -> Result<(), String> {
        // Measure both rectangles before painting their combined shadow.
        let mut rows = [&mut self.lyrics_now, &mut self.lyrics_next];
        let height = painter.screen_height();
        for (row, line) in rows.iter_mut().zip(lines) {
            row.size = row.text.prepare_line(painter, track, line, voice)?;
            row.dimensions = line.position();
        }
        let backdrop = if shadow {
            shadow_quad(rows.iter().zip(lines).filter_map(|(row, line)| {
                let run = &row.text.run;
                (!run.bytes.trim_ascii().is_empty()).then_some((
                    run.parts.as_slice(),
                    row.dimensions.top(height),
                    line.alpha,
                ))
            }))
        } else {
            None
        };
        for (row, line) in rows.into_iter().zip(lines) {
            painter.alpha(window, line.alpha, |window| {
                row.text.draw_line(
                    painter,
                    window,
                    row.dimensions.top(height),
                    line.first_lift_px / painter.screen_width(),
                    backdrop.as_ref().filter(|_| line.current),
                )
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run() -> TextRun {
        TextRun {
            bytes: "Zoë夏".as_bytes().to_vec(),
            lyrics: true,
            glyphs: vec![
                Glyph {
                    end: 4,
                    ..Default::default()
                },
                Glyph {
                    end: 7,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn padded_quad_preserves_independent_scaling_and_empty_syllables() {
        let glyph = Glyph {
            width: 40.,
            height: 16.,
            ..Default::default()
        };
        let storage = Storage {
            width: 144,
            height: 60,
            ..Default::default()
        };
        // At 3x raster quality the logical area occupies 120 x 48 pixels.
        let (width, height) = glyph.padded_size(&storage, 3., 80., 16.);
        assert_eq!((width, height), (96., 20.));
        assert_eq!(
            Glyph::default().padded_size(&storage, 3., 0., 16.),
            (0., 16.)
        );
    }

    #[test]
    fn lyric_passes_share_positions_and_keep_highlights_across_empty_syllables() {
        let mut parts = [1., 1., 1.1, 1.].map(|factor| TextPart {
            center: 0.02,
            width: 0.12,
            height: 0.08,
            factor,
        });
        parts[1].width = 0.;
        let mut vertices = Vec::new();
        for (layer, fill) in [(LyricLayer::Outline, 0.), (LyricLayer::Fill, 1.)] {
            quads(&mut vertices, &parts, 0.2, 0.004, 0.56, layer);
            assert_eq!(vertices.len(), parts.len() * 4);
            for (index, part) in parts.iter().enumerate() {
                let y = if index == 0 { 0.2 - 0.004 } else { 0.2 };
                let area = rectangle(part.center, y, part.width, part.height);
                let quad = area.quad(0.56, Uv::FULL, false, &[]);
                for (vertex, expected) in vertices[index * 4..].iter().zip(quad.vertices) {
                    assert_eq!(vertex.position, expected.position);
                    assert_eq!(vertex.uv, expected.uv);
                    assert_eq!(vertex.color[..2], [fill, f32::from(index == 2)]);
                }
            }
        }
    }

    #[test]
    fn one_shadow_spans_the_line_and_stays_fixed_during_highlights() {
        let mut parts = [-0.24, 0.03, 0.18].map(|center| TextPart {
            center,
            width: 0.12,
            height: 0.035,
            factor: 1.,
        });
        let panel = shadow_quad([(parts.as_slice(), 0.1, 1.)]).unwrap();
        let [left, right, bottom, _] = panel.vertices;
        assert!(left.position[0] < -0.30 && right.position[0] > 0.24);
        assert!(left.position[1] < 0.08 && bottom.position[1] > 0.12);
        assert!(left.normal[2] > 0.5 && left.normal[2] < 1.);
        parts[0].width *= 1.1;
        parts[0].height *= 1.1;
        parts[0].factor = 1.1;
        let zoomed = shadow_quad([(parts.as_slice(), 0.1, 1.)]).unwrap();
        for (a, b) in panel.vertices.iter().zip(zoomed.vertices) {
            assert!((a.position[0] - b.position[0]).abs() < 1e-6);
            assert_eq!(a.position[1], b.position[1]);
        }
        assert!(shadow_quad([([TextPart::default()].as_slice(), 0.1, 1.)]).is_none());
    }

    #[test]
    fn shadow_rectangles_keep_independent_widths_and_overlap_during_the_fade() {
        let row = |width| {
            [TextPart {
                width,
                factor: 1.,
                ..Default::default()
            }]
        };
        let short = row(0.2);
        let long = row(0.6);
        for (first, second) in [(short, long), (long, short)] {
            let panel = |alpha| {
                shadow_quad([(first.as_slice(), 0., 1.), (second.as_slice(), 0.06, alpha)])
                    .unwrap()
                    .vertices
            };
            let full = panel(1.);
            let fading = panel(0.5);
            for (vertex, dim) in full.iter().zip(fading) {
                let [left, right, next_left, next_right] = vertex.color;
                assert_eq!(
                    right - left < next_right - next_left,
                    first[0].width < second[0].width
                );
                // Both masks reach across the midpoint, even in the widest duet layout.
                assert!(2. * vertex.normal[0] > vertex.uv[0] - vertex.uv[1]);
                assert_eq!(dim.position, vertex.position);
                assert_eq!(dim.color, vertex.color);
                assert_eq!(dim.normal[1], 0.5);
                assert_eq!(vertex.normal[1], 1.);
            }
        }
    }

    #[test]
    fn shadows_precede_all_ink_and_failures_restore_the_shader() {
        use LyricLayer::*;
        let mut colors = crate::display::no_highlight();
        colors.fill = [1.; 4];
        for (shadow, failure, expected) in [
            (false, None, &[Outline, Fill][..]),
            (true, None, &[Shadow, Outline, Fill]),
            (true, Some(Shadow), &[Shadow]),
            (true, Some(Outline), &[Shadow, Outline]),
            (true, Some(Fill), &[Shadow, Outline, Fill]),
        ] {
            let mut layers = Vec::new();
            let mut enabled = false;
            let result = paint_lyrics(
                &mut enabled,
                &colors,
                shadow,
                |enabled, colors| *enabled = colors.fill[3] >= 0.,
                |enabled, layer| {
                    assert!(*enabled);
                    layers.push(layer);
                    if failure == Some(layer) {
                        Err(layer)
                    } else {
                        Ok(())
                    }
                },
            );
            assert_eq!(result.err(), failure);
            assert!(!enabled);
            assert_eq!(layers, expected);
        }
    }

    #[test]
    fn repeated_syllables_upload_once_but_keep_their_own_highlights() {
        let mut line = run();
        line.bytes.extend_from_slice("Zoë".as_bytes());
        line.glyphs.push(Glyph {
            end: line.bytes.len(),
            factor: 1.4,
            ..Default::default()
        });
        let mut uploads = 0;
        let mut textures = Vec::new();
        rebuild(
            &mut line,
            &mut textures,
            true,
            &mut Syllables::new(),
            |bytes| {
                uploads += 1;
                Ok::<_, ()>((
                    uploads,
                    TextSize {
                        width: bytes.len() as f32,
                        height: 7.,
                    },
                ))
            },
        )
        .unwrap();
        assert_eq!(uploads, 2);
        assert_eq!(textures, [1, 2, 1]);
        assert_eq!(line.glyphs[2].width, 4.);
        assert_eq!(line.glyphs[2].height, 7.);
        assert_ne!(line.glyphs[0].factor, line.glyphs[2].factor);
    }

    #[test]
    fn alternating_singers_reuse_their_last_phrase_only() {
        use crate::charts::types::Syllable;
        let mut track = VocalLine::default();
        for word in ["Zoë", "夏", "hey", "you", "夏", "夏", "Zoë", "go"] {
            track.append(Syllable {
                text: word.into(),
                ..Default::default()
            });
        }
        let mut run = TextRun::default();
        let mut images = Vec::new();
        let mut uploads = 0;
        let mut voices = [Syllables::new(), Syllables::new()];
        let mut sing = |voice: usize, start, zoom| {
            let line = Line {
                start,
                zoom: vec![zoom, 1.],
                ..Default::default()
            };
            let changed = run.update_lyrics(&track, &line);
            rebuild(&mut run, &mut images, changed, &mut voices[voice], |word| {
                uploads += 1;
                Ok::<_, ()>((
                    uploads,
                    TextSize {
                        width: word.len() as f32,
                        height: 7.,
                    },
                ))
            })
            .unwrap();
            assert_eq!(run.glyphs[0].factor, zoom);
            assert_eq!(run.glyphs[0].width, track.syllable(start).len() as f32);
            assert_eq!(run.glyphs[1].height, 7.);
            images.clone()
        };
        assert_eq!(sing(0, 0, 1.), [1, 2]);
        assert_eq!(sing(1, 2, 1.), [3, 4]);
        for _ in 0..60 {
            assert_eq!(sing(0, 0, 1.2), [1, 2]);
            assert_eq!(sing(1, 2, 1.1), [3, 4]);
        }
        assert_eq!(sing(0, 4, 1.4), [2, 2]);
        assert_eq!(sing(0, 6, 1.), [5, 6]);
        assert_eq!(uploads, 6);
    }

    #[test]
    fn rejected_gl_transfers_retry_unchanged_labels_and_lyrics() {
        for lyrics in [false, true] {
            let mut run = run();
            if !lyrics {
                run.update_label(b"score");
            }
            let mut cache = Syllables::new();
            let mut images = Vec::new();
            for attempt in 1..=3 {
                let uploaded = rebuild(&mut run, &mut images, attempt == 1, &mut cache, |_| {
                    Ok::<_, ()>((attempt, TextSize::default()))
                })
                .unwrap();
                finish_upload(&mut run, &mut cache, attempt != 1);
                // Even on a soft GL failure the current draw must have
                // one slot per glyph, followed by a retry next frame.
                assert_eq!(images.len(), run.glyphs.len());
                assert_eq!(uploaded, attempt <= 2);
                assert!(images.iter().all(|&image| image == attempt.min(2)));
            }
        }
    }

    #[test]
    fn retries_the_full_phrase_after_an_interrupted_upload() {
        let mut run = run();
        let mut cache = Syllables::new();
        let mut images = vec![b"old".to_vec()];
        let result = rebuild(&mut run, &mut images, true, &mut cache, |word| {
            if word == "夏".as_bytes() {
                return Err("upload");
            }
            Ok((
                word.to_vec(),
                TextSize {
                    width: 9.,
                    height: 5.,
                },
            ))
        });
        assert_eq!(result, Err("upload"));
        assert!(cache.is_empty());
        assert_eq!(images, ["Zoë".as_bytes()]);
        rebuild(&mut run, &mut images, false, &mut cache, |word| {
            Ok::<_, ()>((
                word.to_vec(),
                TextSize {
                    width: word.len() as f32,
                    height: 7.,
                },
            ))
        })
        .unwrap();
        assert_eq!(images, ["Zoë".as_bytes(), "夏".as_bytes()]);
        assert_eq!(run.glyphs[0].width, 4.);
        assert_eq!(run.glyphs[1].height, 7.);
        run.glyphs[0].factor = 1.5;
        rebuild(&mut run, &mut images, false, &mut cache, |_| Err(())).unwrap();
    }

    #[test]
    fn changing_a_label_reuses_only_its_own_image_and_retries_failed_uploads() {
        let mut run = TextRun::default();
        let mut images = vec![17];
        assert!(run.update_label(b"100"));
        let previous = take_label(&run, &mut images, true);
        assert_eq!(previous, Some(17));
        let result = rebuild(&mut run, &mut images, true, &mut Syllables::new(), |_| {
            Err("upload")
        });
        assert_eq!(result, Err("upload"));
        assert!(images.is_empty());
        assert!(!run.update_label(b"100"));
        rebuild(&mut run, &mut images, false, &mut Syllables::new(), |_| {
            Ok::<_, ()>((19, TextSize::default()))
        })
        .unwrap();
        assert_eq!(images, [19]);
        assert_eq!(take_label(&run, &mut images, false), None);
        run.lyrics = true;
        assert_eq!(take_label(&run, &mut images, true), None);
        run.lyrics = false;
        images.push(19);
        assert_eq!(take_label(&run, &mut images, true), None);
        assert_eq!(images, [19, 19]);
    }

    #[test]
    fn changing_a_label_replaces_the_pixels_even_with_one_glyph() {
        let mut run = TextRun::default();
        let mut images = Vec::new();
        for word in [b"left".as_slice(), b"right", b""] {
            let changed = run.update_label(word);
            rebuild(&mut run, &mut images, changed, &mut Syllables::new(), |s| {
                Ok::<_, ()>((s.to_vec(), TextSize::default()))
            })
            .unwrap();
            assert_eq!(images, [word]);
        }
    }
}

#[cfg(test)]
mod menu_tests {
    use super::*;
    #[test]
    fn failed_loads_are_retried_and_successes_are_cached_by_displayed_bytes() {
        let mut menu = menu_labels(true);
        assert!(menu.get(b"Join", |_| Err("missing")).is_err());
        let style = include_str!("../../data/themes/default/instrumentmenu_option.svg");
        let label = menu
            .get(b"Join", |instrument| {
                assert!(instrument);
                Ok::<_, &str>(text(crate::graph::text_theme(style).unwrap(), 1.25))
            })
            .unwrap();
        assert_eq!(label.style.as_ref().unwrap().font.scale, 2.5);
        let cached = menu.get(b"Join", |_| Err("changed")).unwrap();
        assert_eq!(cached.style.as_ref().unwrap().font.scale, 2.5);
        assert!(menu.get(b"join", |_| Err("different")).is_err());
        assert!(menu.get(b"Join\0", |_| Err("different")).is_err());
    }
}

#[test]
fn overlapping_ratings_reuse_each_caption_across_frames() {
    let mut ratings = super::FeedbackLabels::new(TextTheme::default(), 1.);
    let mut translations = 0;
    let mut changes = 0;
    for _ in 0..60 {
        for (key, twice) in [("HOLD", false), ("Perfect!", true), ("FAIL!", false)] {
            let (caption, popup) = ratings
                .entry(key, twice, 0, |s| {
                    translations += 1;
                    Ok::<_, ()>(format!("{s}!"))
                })
                .unwrap();
            assert_eq!(caption, &format!("{key}{}", if twice { "!!" } else { "!" }));
            changes += usize::from(popup.run.update_label(caption.as_bytes()));
        }
    }
    assert_eq!(changes, 3);
    assert_eq!(translations, 4);
    let failed = ratings.entry("HOLD", false, 1, |_| Err("missing"));
    assert!(failed.is_err());
    let (caption, popup) = ratings
        .entry("HOLD", false, 1, |_| Ok::<_, ()>("Halten".into()))
        .unwrap();
    assert_eq!(caption, "Halten");
    assert!(popup.run.update_label(caption.as_bytes()));
}
