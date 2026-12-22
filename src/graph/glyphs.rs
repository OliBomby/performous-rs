//! Texture reuse across labels, sung phrases and highlight-only updates.
use super::text::{LabelStyle, TextLayout};
use super::types::{
    Align, DrawState, Layout, Line, LyricColors, Painter, TextPart, TextRun, TextSize, TextTheme,
    Texture, VocalLine,
};
use crate::textures::{
    layout, rectangle,
    types::{Uv, Vertex},
};
use std::collections::BTreeMap;

/// Each screen retains unselected labels until its theme is dropped.
/// The animated selection uses a separate texture and style.
pub struct MenuLabels {
    instrument: bool,
    labels: BTreeMap<Vec<u8>, Box<Text>>,
}

pub fn menu_labels(instrument: bool) -> Box<MenuLabels> {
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

    pub fn draw_option(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        bytes: &[u8],
        area: &Layout,

        height: f32,
    ) -> Result<f32, String> {
        let label = self.get(bytes, |instrument| {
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
        })?;
        Ok(label.label(painter, window, bytes, area, height)?.width)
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
    row: Option<usize>,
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
    Outline,
    Fill,
}

fn bounds(part: &TextPart, y: f32) -> Layout {
    rectangle(part.center, y, part.width, part.height)
}

fn quads(out: &mut Vec<Vertex>, parts: &[TextPart], y: f32, height: f32, layer: LyricLayer) {
    out.clear();
    out.reserve(4 * parts.len());
    for part in parts {
        // In lyric mode core.frag uses the first two vertex color channels
        // to select the mask and palette for each occurrence of a syllable.
        let fill = f32::from(layer == LyricLayer::Fill);
        let active = f32::from(part.factor > 1.);
        let mut quad = bounds(part, y).quad(height, Uv::FULL, false, &[]);
        for vertex in &mut quad.vertices {
            vertex.color = [fill, active, 0., 1.];
        }
        out.extend(quad.vertices);
    }
}

// Finish the entire row of outlines before drawing any fill. Restore the
// normal texture shader even if either pass fails.
fn paint_lyrics<T, E>(
    target: &mut T,
    colors: &LyricColors,
    set: impl Fn(&mut T, &LyricColors),
    mut draw: impl FnMut(&mut T, LyricLayer) -> Result<(), E>,
) -> Result<(), E> {
    set(target, colors);
    let result = draw(target, LyricLayer::Outline).and_then(|()| draw(target, LyricLayer::Fill));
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

impl Text {
    pub fn area(&mut self) -> &mut Layout {
        &mut self.area
    }
    pub fn set_align(&mut self, align: Align) {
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

    pub fn draw_simple(&self, painter: &Painter, window: &mut DrawState) -> std::io::Result<()> {
        if let Some(image) = self.images.first() {
            painter.image_at(window, image, &self.area)?;
        }
        Ok(())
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
            painter
                .image_at(window, &self.images[0], &bounds(part, area.top(height)))
                .map_err(|error| error.to_string())?;
        }
        Ok(size)
    }

    pub(super) fn song_line(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        track: &VocalLine,
        line: &Line,
        area: &Layout,
        voice: usize,
    ) -> Result<TextSize, String> {
        let changed = self.run.update_lyrics(track, line);
        self.upload(painter, changed, Some(voice))?;
        // Keep positions per singer so alternating duet lines don't re-shape
        // the text every frame. A row is fixed for the lifetime of a track.
        let cached = &mut self.voices[voice];
        if cached.row != Some(line.start) {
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
            cached.row = Some(line.start);
        }
        let size = super::theme::lyric_layout(
            self.run.measured_parts(),
            &cached.origins,
            area.left(),
            self.align as u8,
            1366.,
        );
        let height = painter.screen_height();
        let y = area.top(height);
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
            let width = glyph.width * style.font.scale;
            if width > 0. {
                let padding = ((image.storage().width as f32 - width) / 2.)
                    .round()
                    .max(0.);
                part.width *= (width + 2. * padding) / width;
            }
        }
        let ink = &style.ink;
        paint_lyrics(
            window,
            &self.colors,
            |window, colors| painter.lyric_colors(window.binding.handles.blocks.lyrics, colors),
            |window, layer| {
                match layer {
                    LyricLayer::Outline if !ink.stroke_enabled || ink.border <= 0. => return Ok(()),
                    LyricLayer::Fill if !ink.fill_enabled => return Ok(()),
                    _ => {}
                }
                quads(&mut self.vertices, &self.run.parts, y, height, layer);
                painter.glyph_quads(window, &self.images, &self.vertices)
            },
        )?;
        Ok(size)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::types::Glyph;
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
            quads(&mut vertices, &parts, 0.2, 0.56, layer);
            assert_eq!(vertices.len(), parts.len() * 4);
            for (index, part) in parts.iter().enumerate() {
                let area = rectangle(part.center, 0.2, part.width, part.height);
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
    fn outlines_precede_fills_and_failures_restore_the_shader() {
        use LyricLayer::*;
        let mut colors = crate::display::no_highlight();
        colors.fill = [1.; 4];
        for failure in [None, Some(Outline), Some(Fill)] {
            let mut layers = Vec::new();
            let mut enabled = false;
            let result = paint_lyrics(
                &mut enabled,
                &colors,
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
            if failure == Some(Outline) {
                assert_eq!(layers, [Outline]);
            } else {
                assert_eq!(layers, [Outline, Fill]);
            }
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
