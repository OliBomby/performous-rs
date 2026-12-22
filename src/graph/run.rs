//! Textures are keyed by the concatenated bytes and number of parts.
//! Keep the original breaks when the same phrase is split differently,
//! and apply new highlight factors without remeasuring the glyphs.
use super::{
    text_layout,
    types::{Glyph, Line, TextPart, TextRun, TextSize, VocalLine},
};

impl TextRun {
    pub fn update_label(&mut self, text: &[u8]) -> bool {
        self.lyrics = false;
        self.update(std::iter::once((text, 1.)))
    }

    pub fn update_lyrics(&mut self, track: &VocalLine, line: &Line) -> bool {
        self.lyrics = true;
        self.update(line.zoom.iter().enumerate().map(|(i, &factor)| {
            (
                track.syllable(line.start.saturating_add(i)).as_bytes(),
                factor,
            )
        }))
    }

    fn update<'a>(
        &mut self,
        words: impl ExactSizeIterator<Item = (&'a [u8], f32)> + Clone,
    ) -> bool {
        if self.glyphs.len() == words.len() {
            let mut remaining = self.bytes.as_slice();
            let same = self
                .glyphs
                .iter_mut()
                .zip(words.clone())
                .all(|(g, (text, factor))| {
                    let Some(tail) = remaining.strip_prefix(text) else {
                        return false;
                    };
                    remaining = tail;
                    g.factor = factor;
                    true
                });
            if same && remaining.is_empty() {
                return false;
            }
        }
        self.bytes.clear();
        self.glyphs.clear();
        self.glyphs.reserve(words.len());
        for (text, factor) in words {
            self.bytes.extend_from_slice(text);
            self.glyphs.push(Glyph {
                end: self.bytes.len(),
                factor,
                ..Default::default()
            });
        }
        true
    }

    pub(super) fn measured_parts(&mut self) -> &mut [TextPart] {
        self.parts.clear();
        self.parts.extend(self.glyphs.iter().map(|glyph| TextPart {
            width: glyph.width,
            height: glyph.height,
            factor: glyph.factor,
            center: 0.,
        }));
        &mut self.parts
    }

    pub fn place_text(&mut self, left: f32, alignment: u8, target_width: f32) -> TextSize {
        let lyrics = self.lyrics;
        text_layout(self.measured_parts(), left, alignment, lyrics, target_width)
    }
}
