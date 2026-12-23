//! Vocal score integration. Time intervals may straddle more than one syllable.
use crate::animation::remainder;

pub mod types {
    #[derive(Copy, Clone)]
    pub struct Note {
        pub begin: f64,
        pub end: f64,
        pub pitch: f32,
        pub kind: u8,
    }

    #[derive(Copy, Clone)]
    pub struct Light {
        pub index: usize,
        pub fade: f32,
        pub power: f32,
        pub star: bool,
        pub finished: bool,
    }

    #[derive(Copy, Clone)]
    pub struct Feedback {
        pub score: f64,
        pub previous_line: f64,
        pub flash: bool,
        pub activity: u32,
    }

    #[derive(Copy, Clone)]
    pub struct Reading {
        pub detected: bool,
        pub pitch: f64,
        pub frequency: f64,
        pub db: f64,
    }

    pub struct Frame {
        pub player: usize,
        pub frequency: f64,
        pub db: f64,
        pub feedback: Feedback,
        pub light_end: usize,
    }

    #[derive(Default)]
    pub struct Updates {
        pub frames: Vec<Frame>,
        pub lights: Vec<Light>,
    }

    #[derive(Debug, Copy, Clone, PartialEq)]
    pub struct StarColor {
        pub r: f32,
        pub g: f32,
        pub b: f32,
        pub a: f32,
    }

    pub struct Highlight {
        pub power: f32,
        pub stars: Vec<StarColor>,
    }

    #[derive(Default)]
    pub struct Highlights {
        pub notes: Vec<Highlight>,
    }
}

use std::sync::{Arc, Mutex};
use types::{Feedback, Frame, Light, Note, Reading, Updates};

// Multiple microphones can sing the same track. Their feedback is applied
// in scoring order, separately from the immutable, normalized chart.
impl types::Highlights {
    fn resize(&mut self, count: usize) {
        self.notes.resize_with(count, || types::Highlight {
            power: f32::NAN,
            stars: Vec::new(),
        });
    }

    pub fn reset_stars(&mut self, count: usize) {
        self.resize(count);
        for note in &mut self.notes {
            note.stars.clear();
        }
    }

    pub fn reset_power(&mut self, count: usize) {
        self.resize(count);
        for note in &mut self.notes {
            note.power = 0.0;
        }
    }

    pub fn apply(&mut self, lights: &[Light], color: types::StarColor) {
        for light in lights {
            let Some(note) = self.notes.get_mut(light.index) else {
                continue;
            };
            let faded = note.power * light.fade;
            // Keep std::max's operand order for ties and NaN.
            note.power = if light.finished {
                0.0
            } else if faded < light.power {
                light.power
            } else {
                faded
            };
            if light.star {
                note.stars.push(color);
            }
        }
    }
}

pub fn frequency_to_note(frequency: f64, base: f64) -> f64 {
    let pitch = 69.0 + 12.0 * (frequency / base).ln() / std::f64::consts::LN_2;
    if (0.0..=127.0).contains(&pitch) {
        pitch
    } else {
        f64::NAN
    }
}

pub(crate) fn note_to_frequency(pitch: f64, base: f64) -> f64 {
    base * 2.0_f64.powf((pitch - 69.0) / 12.0)
}

pub fn pitch_difference(target: f64, pitch: f64) -> f64 {
    remainder(pitch - target, 12.0)
}

pub fn full(difficulty: u32) -> f64 {
    if difficulty == 2 { 0.2151 } else { 0.5 }
}

pub(crate) fn nonzero(difficulty: u32) -> f64 {
    match difficulty {
        2 => 0.5,
        1 => 1.0,
        _ => 1.5,
    }
}

impl Note {
    fn weight(&self) -> f64 {
        match self.kind {
            b'*' | b'G' => 2.0,
            b'F' | b'R' | b':' | b'+' | b'1'..=b'4' | b'M' | b'L' => 1.0,
            _ => 0.0,
        }
    }

    pub fn maximum(&self) -> f64 {
        self.weight() * (self.end - self.begin)
    }

    pub fn overlap(&self, begin: f64, end: f64) -> f64 {
        let start = if begin < self.begin {
            self.begin
        } else {
            begin
        };
        let finish = if self.end < end { self.end } else { end };
        (finish - start).max(0.0)
    }

    pub fn power(&self, pitch: f64, difficulty: u32) -> f32 {
        if self.kind == b'F' {
            return 1.0;
        }
        let error = pitch_difference(f64::from(self.pitch), pitch).abs();
        let limit = nonzero(difficulty);
        ((limit - error) / (limit - full(difficulty))).clamp(0.0, 1.0) as f32
    }

    pub fn score(&self, pitch: f64, begin: f64, end: f64, difficulty: u32) -> f64 {
        self.weight() * f64::from(self.power(pitch, difficulty)) * self.overlap(begin, end)
    }
}

pub struct Singer {
    notes: Arc<[Note]>,
    factor: f64,
    next: usize,
    note_score: f64,
    line_score: f64,
    line_max: f64,
    feedback: Feedback,
    lights: Vec<Light>,
}

pub fn new_singer(notes: Vec<Note>, factor: f64) -> Box<Singer> {
    Box::new(Singer::new(notes.into(), factor))
}

impl Singer {
    fn new(notes: Arc<[Note]>, factor: f64) -> Self {
        Self {
            notes,
            factor,
            next: 0,
            note_score: 0.0,
            line_score: 0.0,
            line_max: 0.0,
            feedback: Feedback {
                score: 0.0,
                previous_line: -1.0,
                flash: false,
                activity: 0,
            },
            lights: Vec::with_capacity(2),
        }
    }

    pub fn lights(&self) -> &[Light] {
        &self.lights
    }

    fn rank(&mut self) {
        if self.line_max != 0.0 {
            return;
        }
        for note in self.notes[..self.next]
            .iter()
            .rev()
            .take_while(|n| n.kind != b'-')
        {
            self.line_max += self.factor * note.maximum();
        }
        self.feedback.previous_line = if self.line_max > 0.0 {
            self.feedback.flash = true;
            self.line_score / self.line_max
        } else {
            -1.0
        };
        self.line_score = 0.0;
    }

    pub fn advance(
        &mut self,
        begin: f64,
        end: f64,
        detected: bool,
        pitch: f64,
        difficulty: u32,
    ) -> &Feedback {
        self.feedback.activity = if detected {
            1000
        } else {
            self.feedback.activity.saturating_sub(1)
        };
        self.feedback.flash = false;
        self.lights.clear();
        while let Some(&note) = self.notes.get(self.next) {
            if end < note.begin {
                break;
            }
            let duration = note.overlap(begin, end);
            let power = if detected {
                note.power(pitch, difficulty)
            } else {
                0.0
            };
            if detected {
                let added = self.factor * (note.weight() * f64::from(power) * duration);
                self.feedback.score += added;
                self.note_score += added;
                self.line_score += added;
            }
            if note.kind == b'-' {
                self.rank();
            } else {
                self.line_max = 0.0;
            }
            let finished = end >= note.end || note.end.is_nan();
            let star = finished
                && matches!(note.kind, b':' | b'+' | b'*' | b'G')
                && self.note_score / self.factor / note.maximum() > 0.8;
            self.lights.push(Light {
                index: self.next,
                fade: 0.05_f64.powf(duration) as f32,
                power,
                star,
                finished,
            });
            if !finished {
                break;
            }
            self.next += 1;
            self.note_score = 0.0;
        }
        if self.next == self.notes.len() {
            self.rank();
        }
        self.feedback.score = self.feedback.score.clamp(0.0, 1.0);
        &self.feedback
    }
}

/// Only the worker changes scoring state. Presentation takes ownership of all
/// completed ticks in one swap, so it never waits on the worker during drawing.
#[derive(Clone, Default)]
pub struct Session(Arc<Mutex<Scoring>>);

#[derive(Default)]
struct Scoring {
    voices: Vec<(Singer, f64)>,
    tick: usize,
    time: f64,
    pending: Updates,
}

pub fn new_session() -> Box<Session> {
    Box::default()
}

const TIMESTEP: f64 = 0.01;

fn scoring_notes(syllables: &[crate::charts::types::SungNote]) -> Arc<[Note]> {
    syllables
        .iter()
        .map(|n| Note {
            begin: n.begin,
            end: n.end,
            pitch: n.pitch,
            kind: n.kind,
        })
        .collect()
}

impl Session {
    /// Build the complete microphone assignment before the worker starts.
    /// Only the score input is shared, and only within this performance.
    pub(crate) fn for_parts(
        parts: &crate::charts::types::VocalParts,
        selected: &[u16],
    ) -> Box<Self> {
        let mut voices: Vec<(Singer, f64)> = Vec::with_capacity(selected.len());
        for (i, &part) in selected.iter().enumerate() {
            let track = parts.track(usize::from(part));
            let notes = match selected[..i].iter().position(|&previous| previous == part) {
                Some(first) => Arc::clone(&voices[first].0.notes),
                None => scoring_notes(&track.line.notes),
            };
            voices.push((Singer::new(notes, track.factor), track.end));
        }
        Box::new(Self(Arc::new(Mutex::new(Scoring {
            voices,
            ..Scoring::default()
        }))))
    }

    pub fn add_voice(
        &mut self,
        syllables: &[crate::charts::types::SungNote],
        factor: f64,
        end: f64,
    ) {
        self.push(scoring_notes(syllables), factor, end);
    }

    pub fn add(&mut self, notes: Vec<Note>, factor: f64, end: f64) {
        self.push(notes.into(), factor, end);
    }

    fn push(&mut self, notes: Arc<[Note]>, factor: f64, end: f64) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .voices
            .push((Singer::new(notes, factor), end));
    }

    pub fn delay(&self, position: f64) -> f64 {
        let time = self.0.lock().unwrap_or_else(|e| e.into_inner()).time;
        if position.is_nan() {
            TIMESTEP
        } else {
            (time - position).clamp(0.0, TIMESTEP)
        }
    }

    pub fn record(&self, readings: &[Reading], difficulty: u32) {
        self.record_from(readings, difficulty, 0.);
    }

    // Keep pitch history aligned with the chart across a forward seek. A
    // backward seek leaves completed ticks intact, so they cannot score twice.
    pub(crate) fn record_from(&self, readings: &[Reading], difficulty: u32, start: f64) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let tick = state.tick;
        let begin = tick as f64 * TIMESTEP;
        let end = (tick + 1) as f64 * TIMESTEP;
        let scoring_begin = start.clamp(begin, end);
        let Scoring {
            voices, pending, ..
        } = &mut *state;
        for (player, ((voice, limit), reading)) in voices.iter_mut().zip(readings).enumerate() {
            // Compare against the same boundary used to score the previous tick.
            // Note::overlap clips the final tick to the remaining syllable.
            if !limit.is_finite() || begin >= *limit {
                continue;
            }
            let reading = if end <= start {
                Reading {
                    detected: false,
                    pitch: f64::NAN,
                    frequency: f64::NAN,
                    db: f64::NEG_INFINITY,
                }
            } else {
                *reading
            };
            let feedback = *voice.advance(
                scoring_begin,
                end,
                reading.detected,
                reading.pitch,
                difficulty,
            );
            pending.lights.extend_from_slice(voice.lights());
            pending.frames.push(Frame {
                player,
                frequency: reading.frequency,
                db: reading.db,
                feedback,
                light_end: pending.lights.len(),
            });
        }
        state.tick += 1;
        state.time += TIMESTEP;
    }

    pub fn receive(&self, updates: &mut Updates) {
        updates.frames.clear();
        updates.lights.clear();
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::swap(&mut state.pending, updates);
    }
}

#[test]
fn same_part_shares_notes_but_keeps_independent_scores() {
    use crate::charts::{types::SungNote, vocal_part, vocal_parts};
    let mut parts = vocal_parts(0);
    for (name, pitch) in [("A", 60.), ("B", 64.)] {
        let mut track = vocal_part(name, name);
        track.factor = 100.;
        track.end = 0.01;
        track.line.notes.push(SungNote {
            pitch,
            end: track.end,
            kind: b':',
            ..Default::default()
        });
        parts.insert(track);
    }
    let session = Session::for_parts(&parts, &[1, 0, 1]);
    // The worker owns its notes even after the stage releases the chart.
    parts.drop_notes();
    let hit = Reading {
        detected: true,
        pitch: 64.,
        frequency: 329.63,
        db: -15.,
    };
    session.record(
        &[
            hit,
            hit,
            Reading {
                detected: false,
                ..hit
            },
        ],
        0,
    );
    let state = session.0.lock().unwrap();
    let voices = &state.voices;
    assert_eq!(voices[0].0.notes.as_ptr(), voices[2].0.notes.as_ptr());
    assert_ne!(voices[0].0.notes.as_ptr(), voices[1].0.notes.as_ptr());
    assert_eq!(voices[0].0.feedback.score, 1.);
    assert_eq!(voices[1].0.feedback.score, 0.);
    assert_eq!(voices[2].0.feedback.score, 0.);
}
