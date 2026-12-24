//! Textures are keyed by pixel format, concatenated bytes and number of parts.
//! Keep the original breaks when the same phrase is split differently,
//! and apply new highlight factors without remeasuring the glyphs.
use super::{
    text_layout,
    types::{Glyph, Line, TextPart, TextRun, TextSize, VocalLine},
};
use pangocairo::glib::{Unichar, UnicodeScript};

// Visual equivalents in upright fonts, not a transliteration.
fn latin_lookalike(c: char) -> Option<char> {
    Some(match c {
        'А' => 'A',
        'Ӓ' => 'Ä',
        'В' => 'B',
        'С' => 'C',
        'Е' => 'E',
        'Ё' => 'Ë',
        'Н' => 'H',
        'І' => 'I',
        'Ї' => 'Ï',
        'Ј' => 'J',
        'К' => 'K',
        'М' => 'M',
        'О' => 'O',
        'Ӧ' => 'Ö',
        'Р' => 'P',
        'Ѕ' => 'S',
        'Т' => 'T',
        'Х' => 'X',
        'а' => 'a',
        'ӓ' => 'ä',
        'с' => 'c',
        'е' => 'e',
        'ё' => 'ë',
        'і' => 'i',
        'ї' => 'ï',
        'ј' => 'j',
        'о' => 'o',
        'ӧ' => 'ö',
        'р' => 'p',
        'ѕ' => 's',
        'х' => 'x',
        'у' => 'y',
        _ => return None,
    })
}

fn mixed_latin_word(word: &str) -> bool {
    let mut latin = false;
    let mut cyrillic = false;
    for c in word.chars().filter(|c| c.is_alphabetic()) {
        if c.is_ascii() || c.script() == UnicodeScript::Latin {
            latin = true;
        } else if latin_lookalike(c).is_some() {
            cyrillic = true;
        } else {
            return false;
        }
    }
    latin && cyrillic
}

// A single Cyrillic letter can trigger a different font in an otherwise
// Latin word. Inspect the joined line because a note can split any word.
fn display_lyrics(text: &str, glyphs: &mut [Glyph]) -> Option<Vec<u8>> {
    let words = text.split_inclusive(|c: char| !c.is_alphabetic());
    if text.is_ascii() || !words.clone().any(mixed_latin_word) {
        return None;
    }
    let mut letters = words.flat_map(|word| {
        let replace = mixed_latin_word(word);
        word.chars().map(move |c| {
            if replace {
                latin_lookalike(c).unwrap_or(c)
            } else {
                c
            }
        })
    });

    // Keep each note's character count while rebuilding its UTF-8 byte range.
    let mut display = String::with_capacity(text.len());
    let mut start = 0;
    for glyph in glyphs {
        let count = text[start..glyph.end].chars().count();
        display.extend(letters.by_ref().take(count));
        start = glyph.end;
        glyph.end = display.len();
    }
    Some(display.into_bytes())
}

impl TextRun {
    pub fn update_label(&mut self, text: &[u8]) -> bool {
        self.update(false, std::iter::once((text, 1.)))
    }

    pub fn update_lyrics(&mut self, track: &VocalLine, line: &Line) -> bool {
        self.update_syllables(track, line.start, line.zoom.iter().copied())
    }

    pub(super) fn update_syllables(
        &mut self,
        track: &VocalLine,
        start: usize,
        factors: impl ExactSizeIterator<Item = f32> + Clone,
    ) -> bool {
        self.update(
            true,
            factors
                .enumerate()
                .map(|(i, factor)| (track.syllable(start.saturating_add(i)).as_bytes(), factor)),
        )
    }

    fn update<'a>(
        &mut self,
        lyrics: bool,
        words: impl ExactSizeIterator<Item = (&'a [u8], f32)> + Clone,
    ) -> bool {
        if self.lyrics == lyrics && self.glyphs.len() == words.len() {
            let mut remaining = self.original.as_deref().unwrap_or(&self.bytes);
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
        self.lyrics = lyrics;
        self.original = None;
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
        if lyrics
            && let Ok(text) = str::from_utf8(&self.bytes)
            && let Some(display) = display_lyrics(text, &mut self.glyphs)
        {
            // Compare against the chart on subsequent frames, even when
            // the rendered syllables use fewer bytes.
            self.original = Some(std::mem::replace(&mut self.bytes, display));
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

#[test]
fn identical_bytes_need_new_pixels_when_switching_between_labels_and_lyrics() {
    use crate::charts::types::Syllable;
    let mut track = VocalLine::default();
    track.append(Syllable {
        text: "same".into(),
        ..Default::default()
    });
    let line = Line {
        zoom: vec![1.],
        ..Default::default()
    };
    let mut run = TextRun::default();
    assert!(run.update_label(b"same"));
    assert!(run.update_lyrics(&track, &line));
    assert!(!run.update_lyrics(&track, &line));
    assert!(run.update_label(b"same"));
}
