//! Texture reuse across labels, sung phrases and highlight-only updates.
use super::ffi::{
    Align, DrawState, Layout, Line, LyricColors, Painter, TextLayout, TextPart, TextRun, TextSize,
    TextTheme, Texture, VocalLine,
};
use super::text::LabelStyle;
use crate::textures::{
    ffi::{Uv, Vertex},
    layout, rectangle,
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

pub struct Text {
    style: Result<LabelStyle, String>,
    align: Align,
    colors: LyricColors,
    area: Layout,
    run: TextRun,
    images: Vec<std::rc::Rc<Texture>>,
    label_layout: Option<cxx::UniquePtr<TextLayout>>,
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
        label_layout: None,
        vertices: Vec::new(),
    })
}

// Only adjacent, visible syllables with the same shader colors can share
// an upload. Retain the original indices, including gaps for empty images.
fn spans(parts: &[TextPart]) -> impl Iterator<Item = std::ops::Range<usize>> {
    let state =
        |part: &TextPart| (part.width != 0. && part.height != 0.).then_some(part.factor > 1.);
    let mut end = 0;
    parts
        .chunk_by(move |a, b| state(a) == state(b))
        .filter_map(move |group| {
            let start = end;
            end += group.len();
            state(&group[0]).map(|_| start..end)
        })
}

fn bounds(part: &TextPart, y: f32) -> Layout {
    rectangle(part.center, y, part.width, part.height)
}

fn quads(out: &mut Vec<Vertex>, parts: &[TextPart], y: f32, height: f32) {
    out.clear();
    out.reserve(4 * parts.len());
    for part in parts {
        let quad = bounds(part, y).quad(height, Uv::FULL, false, &[]);
        out.extend(quad.vertices);
    }
}

// Draw the active syllable with the replacement colors, then restore
// the shader even when drawing the texture fails.
fn paint_part<T, E>(
    target: &mut T,
    factor: f32,
    colors: &LyricColors,
    set: impl Fn(&mut T, &LyricColors),
    draw: impl FnOnce(&mut T) -> Result<(), E>,
) -> Result<(), E> {
    let highlighted = factor > 1.;
    if highlighted {
        set(target, colors);
    }
    let result = draw(target);
    if highlighted {
        set(target, &crate::display::no_highlight());
    }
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
    mut render: impl FnMut(&[u8]) -> Result<(T, TextSize), E>,
) -> Result<bool, E> {
    // An interrupted rasterization leaves a shorter vector. Retry the
    // entire phrase even when the next call supplies the same bytes.
    if !changed && images.len() == run.glyphs.len() {
        return Ok(false);
    }
    images.clear();
    images.reserve(run.glyphs.len());
    // Font, scale and ink are constant within one phrase. Only the draw
    // calls apply zoom and highlight colors, so equal bytes can share a
    // texture. Borrow the existing bytes and keep no cross-phrase cache.
    let mut seen = BTreeMap::<&[u8], (usize, TextSize)>::new();
    let mut start = 0;
    let multiple = run.glyphs.len() > 1;
    for glyph in &mut run.glyphs {
        let bytes = &run.bytes[start..glyph.end];
        if let Some((index, size)) = seen.get(bytes) {
            images.push(images[*index].clone());
            glyph.width = size.width;
            glyph.height = size.height;
        } else {
            let (image, size) = render(bytes)?;
            glyph.width = size.width;
            glyph.height = size.height;
            if multiple {
                seen.insert(bytes, (images.len(), size));
            }
            images.push(image);
        }
        start = glyph.end;
    }
    Ok(true)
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

    fn upload(&mut self, painter: &Painter, changed: bool) -> Result<(), String> {
        // A cache hit needs no native layout. Open it on the first miss.
        let mut previous = take_label(&self.run, &mut self.images, changed);
        let dynamic_label = previous.is_some();
        let mut phrase = None;
        let uploaded = rebuild(&mut self.run, &mut self.images, changed, |bytes| {
            let renderer = match &mut phrase {
                Some(renderer) => renderer,
                None => phrase.insert(
                    // Keep the original error timing on the first upload.
                    self.style
                        .as_ref()
                        .map_err(String::clone)?
                        .phrase(painter, self.label_layout.take())
                        .map_err(|e| e.to_string())?,
                ),
            };
            let (size, bitmap) = renderer.rasterize(bytes).map_err(|e| e.to_string())?;
            let image = match previous.take() {
                Some(image) => image,
                None => std::rc::Rc::new(painter.blank_texture()),
            };
            image.upload(bitmap, true, 0).map_err(|e| e.to_string())?;
            Ok::<_, String>((image, size))
        })?;
        // Static menu labels need no persistent layout. Keep only the
        // configured Pango layout of a changing label, never its pixels.
        if dynamic_label {
            self.label_layout = phrase.map(|renderer| renderer.into_layout());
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
        self.upload(painter, changed)
    }

    pub fn draw_simple(
        &self,
        painter: &Painter,
        window: &mut DrawState,
    ) -> Result<(), cxx::Exception> {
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
        self.draw(painter, window, area, height)
    }

    pub fn song_line(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        track: &VocalLine,
        line: &Line,
        area: &Layout,
        height: f32,
    ) -> Result<TextSize, String> {
        let changed = self.run.update_lyrics(track, line);
        self.upload(painter, changed)?;
        self.draw(painter, window, area, height)
    }

    fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        area: &Layout,
        height: f32,
    ) -> Result<TextSize, String> {
        let size = self.run.place_text(area.left(), self.align as u8, 1366.);
        let y = area.top(height);
        for range in spans(&self.run.parts) {
            let parts = &self.run.parts[range.clone()];
            let images = &self.images[range];
            paint_part(
                window,
                parts[0].factor,
                &self.colors,
                |window, colors| painter.lyric_colors(window.binding.handles.blocks.lyrics, colors),
                |window| {
                    if let [image] = images {
                        return painter
                            .image_at(window, image, &bounds(&parts[0], y))
                            .map_err(|error| error.to_string());
                    }
                    quads(&mut self.vertices, parts, y, painter.screen_height());
                    painter.glyph_quads(window, images, &self.vertices)
                },
            )?;
        }
        Ok(size)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::ffi::Glyph;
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
    fn lyric_spans_keep_texture_order_and_highlight_boundaries() {
        let mut parts = [1., 0.9, 1.1, 2., 1., 1., 1., 1., 1.].map(|factor| TextPart {
            center: 0.02,
            width: 0.12,
            height: 0.08,
            factor,
        });
        parts[1].center = -0.5;
        parts[5].width = 0.;
        parts[6].height = 0.;
        assert_eq!(spans(&parts).collect::<Vec<_>>(), [0..2, 2..4, 4..5, 7..9]);
        let mut vertices = Vec::new();
        for range in spans(&parts) {
            quads(&mut vertices, &parts[range.clone()], 0.2, 0.56);
            assert_eq!(vertices.len(), range.len() * 4);
            for (index, part) in parts[range].iter().enumerate() {
                let area = rectangle(part.center, 0.2, part.width, part.height);
                let quad = area.quad(0.56, Uv::FULL, false, &[]);
                for (vertex, expected) in vertices[index * 4..].iter().zip(quad.vertices) {
                    assert_eq!(vertex.position, expected.position);
                    assert_eq!(vertex.uv, expected.uv);
                }
            }
        }
        assert_eq!(spans(&[]).count(), 0);
    }

    #[test]
    fn only_active_syllables_upload_colors_and_failure_clears_the_highlight() {
        let mut colors = crate::display::no_highlight();
        colors.new_fill = [0.5; 4];
        let mut writes = Vec::new();
        for factor in [0.5, 1., 1.01] {
            let result = paint_part(
                &mut writes,
                factor,
                &colors,
                |log, colors| log.push(colors.new_fill[0]),
                |log| {
                    log.push(1.);
                    Err::<(), _>("draw failed")
                },
            );
            assert_eq!(result, Err("draw failed"));
        }
        assert_eq!(writes, [1., 1., 0.5, 1., -1.]);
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
        rebuild(&mut line, &mut textures, true, |bytes| {
            uploads += 1;
            Ok::<_, ()>((
                uploads,
                TextSize {
                    width: bytes.len() as f32,
                    height: 7.,
                },
            ))
        })
        .unwrap();
        assert_eq!(uploads, 2);
        assert_eq!(textures, [1, 2, 1]);
        assert_eq!(line.glyphs[2].width, 4.);
        assert_eq!(line.glyphs[2].height, 7.);
        assert_ne!(line.glyphs[0].factor, line.glyphs[2].factor);
    }

    #[test]
    fn retries_the_full_phrase_after_an_interrupted_upload() {
        let mut run = run();
        let mut images = vec![b"old".to_vec()];
        let result = rebuild(&mut run, &mut images, true, |word| {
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
        assert_eq!(images, ["Zoë".as_bytes()]);
        rebuild(&mut run, &mut images, false, |word| {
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
        rebuild(&mut run, &mut images, false, |_| Err(())).unwrap();
    }

    #[test]
    fn changing_a_label_reuses_only_its_own_image_and_retries_failed_uploads() {
        let mut run = TextRun::default();
        let mut images = vec![17];
        assert!(run.update_label(b"100"));
        let previous = take_label(&run, &mut images, true);
        assert_eq!(previous, Some(17));
        let result = rebuild(&mut run, &mut images, true, |_| Err("upload"));
        assert_eq!(result, Err("upload"));
        assert!(images.is_empty());
        assert!(!run.update_label(b"100"));
        rebuild(&mut run, &mut images, false, |_| {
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
            rebuild(&mut run, &mut images, changed, |s| {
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
