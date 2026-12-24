//! Song timing shared by chart parsers, the picker and the stage.
use super::initial_tempo;
use super::types::{Section, Tempo, Timeline};

pub enum Seek<'a> {
    Section(&'a Section),
    Relative(f64),
}

pub fn timeline() -> Timeline {
    Timeline {
        tempos: Vec::new(),
        beats: Vec::new(),
        sections: Vec::new(),
        preview: f64::NAN,
    }
}

impl Timeline {
    /// A MIDI header replaces the last tempo established by the chart.
    pub fn initial_bpm(&mut self, bpm: f32, gap: f64) -> Result<(), &'static str> {
        let first = initial_tempo(bpm, gap)?;
        self.tempos.pop();
        self.tempos.push(first);
        Ok(())
    }

    /// Cache entries use single-precision BPM, no gap, and defer validation
    /// until the chart is opened. Preserve that order for old song caches.
    pub(crate) fn cached_bpm(&mut self, bpm: f64) {
        self.tempos.push(Tempo {
            tick: 0.0,
            begin: 0.0,
            step: 15.0 / f64::from(bpm as f32),
        });
    }

    pub fn prepare_tempos(&mut self) -> Result<(), &'static str> {
        if let Some(first) = self.tempos.first() {
            let gap = first.begin;
            let bpm = (15.0 / first.step) as f32;
            self.tempos.clear();
            self.initial_bpm(bpm, gap)?;
        }
        Ok(())
    }

    pub(crate) fn append_beats(&mut self, beats: Vec<f64>) {
        // Preview analysis and later chart loads can both contribute beats.
        // Transfer the first allocation directly into the live song.
        if self.beats.is_empty() {
            self.beats = beats;
        } else {
            self.beats.extend(beats);
        }
    }

    pub fn preview_start(&mut self, band: bool, duration: f64) -> f64 {
        // Cache even a fallback after a failed duration probe. An explicit
        // zero is a request to start at the beginning.
        if self.preview.is_nan() {
            self.preview = if band || duration < 50.0 { 5.0 } else { 30.0 };
        }
        self.preview
    }

    fn previous(&self, position: f64) -> Option<usize> {
        // Multiple XML melodies can append overlapping ranges in file order.
        self.sections.iter().rposition(|s| s.begin < position - 1.0)
    }

    pub fn seek(&self, position: f64, forward: bool) -> Seek<'_> {
        let section = if forward {
            self.sections.iter().position(|s| s.begin > position)
        } else {
            self.previous(position)
        };
        match section {
            Some(i) => Seek::Section(&self.sections[i]),
            None => Seek::Relative(if forward { 5. } else { -5. }),
        }
    }

    pub fn clock_text(&self, seconds: u32) -> String {
        let mut text = String::new();
        self.write_clock(seconds, 0., &mut text);
        text
    }

    pub(crate) fn write_clock(&self, seconds: u32, gap: f64, text: &mut String) {
        use std::fmt::Write;
        text.clear();
        write!(text, "{:02}:{:02}", seconds / 60, seconds % 60).expect("writing to a String");
        // The timer applies an additional one-second delay to the seek rule.
        if let Some(i) = self.previous(f64::from(seconds) - gap - 1.0) {
            text.push_str(" - ");
            text.push_str(&self.sections[i].name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_replacement_and_note_reload_keep_the_initial_gap() {
        let mut song = timeline();
        song.initial_bpm(123.456, -0.5).unwrap();
        let step = song.tempos[0].step;
        song.tempos.push(initial_tempo(135.0, 3.25).unwrap());
        song.initial_bpm(150.0, 0.0).unwrap();
        assert_eq!(song.tempos.len(), 2);
        assert_eq!(song.tempos[1].step, 0.1);
        assert!(song.initial_bpm(0.0, 0.0).is_err());
        assert_eq!(song.tempos.len(), 2);
        song.prepare_tempos().unwrap();
        assert_eq!(song.tempos.len(), 1);
        assert_eq!(song.tempos[0].begin, -0.5);
        assert_eq!(song.tempos[0].step, step);
    }

    #[test]
    fn invalid_cache_tempo_is_rejected_when_loading_notes() {
        let mut song = timeline();
        song.cached_bpm(0.0);
        assert!(song.tempos[0].step.is_infinite());
        assert_eq!(song.prepare_tempos(), Err("Invalid BPM value"));
        assert!(song.tempos.is_empty());
    }

    #[test]
    fn beat_sources_retain_their_order_across_note_reloads() {
        let mut song = timeline();
        let beats = vec![3.0, 3.5];
        let first = beats.as_ptr();
        song.append_beats(beats);
        assert_eq!(song.beats.as_ptr(), first);
        song.append_beats(vec![]);
        song.append_beats(vec![0.0, 0.25]);
        song.prepare_tempos().unwrap();
        assert_eq!(song.beats, [3.0, 3.5, 0.0, 0.25]);
    }
}
