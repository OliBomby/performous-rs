//! Assemble the optional combined vocal line before correcting overlaps.
//! Keep the input order for equal timestamps, including sentence breaks.
use super::types::{Correction, Melody, Summary, SungNote, Syllable, Tempo, VocalLine, Voice};
use crate::vocals::types::Note;

pub fn together(tracks: &[Melody]) -> Voice {
    let mut voice = Voice::default();
    let mut remaining = Vec::new();
    for melody in tracks {
        let v = &melody.voice;
        voice.low = voice.low.min(v.low);
        voice.high = voice.high.max(v.high);
        if !v.notes.is_empty() {
            remaining.push(v.notes.as_slice());
        }
    }
    // The first nonempty track contributes the first note regardless of
    // starting time. Later notes are selected in chronological order.
    let mut next = (!remaining.is_empty()).then_some(0);
    while let Some(index) = next {
        let note = &remaining[index][0];
        let end = note.end;
        voice.notes.push(note.clone());
        remaining[index] = &remaining[index][1..];
        next = None;
        let mut earliest = 0.0;
        for (i, notes) in remaining.iter_mut().enumerate() {
            while notes.first().is_some_and(|n| n.begin < end) {
                *notes = &notes[1..];
            }
            if let Some(n) = notes.first()
                && (next.is_none() || n.begin < earliest)
            {
                next = Some(i);
                earliest = n.begin;
            }
        }
    }
    voice
}

// Keep one UTF-8 allocation per live track. The parser needs individually
// editable syllables only until overlap correction and transposition finish.
impl VocalLine {
    pub fn append(&mut self, syllable: Syllable) {
        self.text.push_str(&syllable.text);
        self.notes.push(SungNote {
            begin: syllable.begin,
            end: syllable.end,
            pitch: syllable.pitch,
            previous: syllable.previous,
            kind: syllable.kind,
            text_end: self.text.len(),
        });
    }

    pub fn syllable(&self, index: usize) -> &str {
        let Some(note) = self.notes.get(index) else {
            return "";
        };
        let begin = if index == 0 {
            0
        } else {
            self.notes[index - 1].text_end
        };
        self.text.get(begin..note.text_end).unwrap_or_default()
    }
}

impl Voice {
    pub fn take_line(&mut self) -> VocalLine {
        let mut line = VocalLine {
            notes: Vec::with_capacity(self.notes.len()),
            text: String::with_capacity(self.notes.iter().map(|n| n.text.len()).sum()),
        };
        for note in std::mem::take(&mut self.notes) {
            line.append(note);
        }
        line
    }

    pub fn normalize(&mut self, tempos: &[Tempo]) -> Result<Summary, &'static str> {
        let mut result = Summary::default();
        let mut read = 0;
        let mut write = 0;
        // Compact in place. A joined pair consumes both inputs and the
        // resulting note is not reconsidered against a third one.
        while read < self.notes.len() {
            let mut consumed = 1;
            let (left, right) = self.notes.split_at_mut(read + 1);
            let current = &mut left[read];
            if current.kind == b'-' {
                current.end = current.begin;
            } else if let Some(next) = right.first()
                && next.kind != b'-'
                && current.end > next.begin
            {
                let step = tempos
                    .iter()
                    .rev()
                    .find(|t| t.begin <= current.begin)
                    .ok_or("No BPM definition prior to this note...")?
                    .step;
                let end = next.begin - step;
                let length = end - current.begin;
                let join = length < step;
                result.corrections.push(Correction {
                    first: current.text.clone(),
                    second: next.text.clone(),
                    end,
                    length,
                    join,
                });
                if join {
                    consumed = 2;
                    current.text.push('-');
                    current.text.push_str(&next.text);
                    current.end = next.end;
                } else {
                    current.end = end;
                }
            }
            if write != read {
                self.notes.swap(write, read);
            }
            read += consumed;
            write += 1;
        }
        self.notes.truncate(write);
        if self.low <= 0.0 {
            result.shift = (1.0 - (self.low / 12.0).floor()) * 12.0;
            self.low += result.shift;
            self.high += result.shift;
            for note in &mut self.notes {
                note.pitch += result.shift;
                note.previous += result.shift;
            }
        }
        result.begin = self.notes.first().map_or(0.0, |n| n.begin);
        result.end = self.notes.last().map_or(0.0, |n| n.end);
        let mut total = 0.0;
        for n in &self.notes {
            total += Note {
                begin: n.begin,
                end: n.end,
                kind: n.kind,
                pitch: n.pitch,
            }
            .maximum();
        }
        result.factor = 1.0 / total;
        Ok(result)
    }
}
