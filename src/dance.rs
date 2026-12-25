//! Dance chart clock, panel state and scoring. Chart time freezes during stops.
#[cfg(test)]
mod tests;
mod track;
pub use track::Lane;
pub(crate) use track::lane;
#[cfg(test)]
use track::ordered_steps;
mod session;
pub use session::{Session, session};
mod view;
use view::new_view;
pub use view::{View, icon, tail};

pub mod types {
    #[derive(Clone, Copy, Default)]
    pub struct Step {
        pub begin: f64,
        pub end: f64,
        pub panel: u32,
        pub mine: bool,
        pub hit: bool,
        pub released: bool,
        pub release_time: f64,
        pub error: f64,
        pub score: i32,
    }

    pub(crate) use crate::{
        charts::types::{DanceTracks, Steps},
        display::types::{DanceNote, Matrix},
        graph::types::{DrawState, Painter},
        instrument::{Artwork, Overlay, Tracks},
        textures::types::Vertex,
    };
    #[derive(Clone, Copy, Default)]
    pub struct Stop {
        pub time: f64,
        pub duration: f64,
    }

    #[derive(Default)]
    pub struct Score {
        pub points: f64,
        pub streak: i32,
        pub longest: i32,
        pub milestone: i32,
    }

    pub struct Frame {
        pub time: f64,
        pub stopped: bool,
        /// Expired steps that required input from the dancer.
        pub passed: usize,
    }

    pub struct Layout {
        pub panels: u32,
        pub scale: f32,
        pub x: [f32; 10],
        pub cursor: f32,
        pub width: f32,
    }

    pub struct Beat {
        pub y: f32,
        pub alpha: f32,
        pub texture: f32,
    }

    pub struct Arrow {
        pub index: usize,
        pub x: f32,
        pub y: f32,
        pub kind: i32,
        pub middle: f32,
        pub length: f32,
        pub glow: bool,
        pub holding: bool,
    }

    pub struct Icon {
        pub vertices: [Vertex; 4],
    }

    pub struct Tail {
        pub vertices: [Vertex; 6],
    }
    #[derive(Default)]
    pub struct Feedback {
        pub label: &'static str,
        pub glow: f32,
        pub depth: f32,
        pub alpha: f32,
        pub width: f32,
        pub height: f32,
    }

    pub(super) struct Run {
        pub kind: i32,
        pub draws: std::ops::Range<usize>,
        pub vertices: std::ops::Range<usize>,
        pub translate_rank: bool,
        pub feedback: Feedback,
    }
    #[derive(Default)]
    pub(super) struct Scene {
        pub beats: Vec<Vertex>,
        pub vertices: Vec<Vertex>,
        pub draws: Vec<crate::graph::types::SpriteDraw>,
        pub runs: Vec<Run>,
    }

    pub struct LaneFrame<'a> {
        pub time: f64,
        pub beats: &'a [f64],
        pub menu: bool,
    }
    pub struct Viewport {
        pub center: f32,
        pub width: f32,
        pub transform: Matrix,
    }
}

use types::{Arrow, Beat, Frame, Layout, Score, Step, Stop};

const WINDOW: f64 = 0.15;
const PANELS: usize = 10;

fn accuracy(error: f64) -> f64 {
    1.0 - error.abs() / WINDOW
}

pub fn points(error: f64) -> i32 {
    let a = accuracy(error);
    for (threshold, score) in [(0.9, 50), (0.8, 40), (0.7, 30), (0.6, 20), (0.4, 15), (0.2, 10)] {
        if a > threshold {
            return score;
        }
    }
    5
}

#[derive(Default)]
pub struct Dance {
    stops: Vec<Stop>,
    stopped: bool,
    steps: Vec<Step>,
    max_points: f64,
    earliest: Vec<f64>,
    next: usize,
    active: [Option<usize>; PANELS],
    pressed: [bool; PANELS],
    score: Score,
}

pub fn player(tracks: &crate::charts::types::DanceTracks) -> Box<Dance> {
    new_dance(
        tracks
            .stops
            .iter()
            .map(|s| Stop {
                time: s.begin,
                duration: s.duration,
            })
            .collect(),
    )
}

pub fn playable(chart: &crate::charts::types::Steps) -> Vec<Step> {
    chart
        .arrows
        .iter()
        .filter(|a| a.panel < PANELS as u32 && a.begin.is_finite() && a.end.is_finite())
        .map(|a| Step {
            begin: a.begin,
            end: a.end,
            panel: a.panel,
            mine: a.kind == b'M',
            error: f64::NAN,
            ..Default::default()
        })
        .collect()
}

pub fn new_dance(stops: Vec<Stop>) -> Box<Dance> {
    Box::new(Dance {
        stops,
        ..Dance::default()
    })
}

impl Score {
    fn end_streak(&mut self) {
        self.streak = 0;
        self.milestone = 0;
    }

    fn hit_mine(&mut self, penalty: bool) {
        if penalty {
            self.points -= 50.;
        }
        self.end_streak();
    }
}

impl Dance {
    pub fn set_steps(&mut self, mut steps: Vec<Step>) {
        // Keep equal-end notes in the order supplied by the renderer.
        steps.sort_by(|a, b| a.end.total_cmp(&b.end));
        // Steps are in end order. A long hold can start before many shorter
        // notes, so the first future tap alone cannot terminate a hit search.
        self.earliest.resize(steps.len(), f64::INFINITY);
        let mut earliest = f64::INFINITY;
        self.max_points = 0.;
        for (start, step) in self.earliest.iter_mut().zip(&steps).rev() {
            earliest = earliest.min(step.begin);
            *start = earliest;
            if !step.mine {
                self.max_points += 50.;
            }
        }
        self.steps = steps;
        self.next = 0;
        self.active.fill(None);
    }

    pub(crate) fn reset_score(&mut self) {
        self.score = Score::default();
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
    pub fn score(&self) -> &Score {
        &self.score
    }
    pub fn pressed(&self, panel: u32) -> bool {
        self.pressed.get(panel as usize).copied().unwrap_or(false)
    }
    pub fn factor(&self) -> f64 {
        if self.max_points == 0. {
            1.0
        } else {
            10_000.0 / self.max_points
        }
    }

    fn resolve_stops(&self, mut time: f64) -> (f64, bool) {
        for stop in &self.stops {
            if stop.time >= time {
                break;
            }
            if time < stop.time + stop.duration {
                return (stop.time, true);
            }
            time -= stop.duration;
        }
        (time, false)
    }

    pub fn chart_time(&self, time: f64) -> f64 {
        self.resolve_stops(time).0
    }

    pub fn begin_frame(&mut self, song_time: f64) -> Frame {
        let frame = self.queued_frame(song_time);
        self.advance(frame.time);
        frame
    }

    /// Resolve the display clock but let queued inputs precede frame expiry.
    pub(crate) fn queued_frame(&mut self, song_time: f64) -> Frame {
        let was_stopped = self.stopped;
        let (time, stopped) = self.resolve_stops(song_time);
        self.stopped = stopped;
        Frame {
            time,
            stopped: stopped && !was_stopped,
            passed: self.expired(time).filter(|step| !step.mine).count(),
        }
    }

    fn expired(&self, time: f64) -> impl Iterator<Item = &Step> {
        self.steps[self.next..]
            .iter()
            .take_while(move |step| time > step.end + WINDOW)
    }

    // A queued press can still be inside a window that has closed by the
    // frame boundary. Only expire steps up to the event being processed.
    fn advance(&mut self, time: f64) {
        let end = self.next + self.expired(time).count();
        for step in &mut self.steps[self.next..end] {
            if step.hit {
                if !step.mine {
                    self.score.points += f64::from(step.score);
                }
                if !step.released {
                    step.released = true;
                    step.release_time = time;
                }
            } else if !step.mine {
                self.score.end_streak();
            }
        }
        self.next = end;
    }

    pub fn input(&mut self, time: f64, panel: u32, pressed: bool, penalty: bool) {
        self.advance(time);
        let p = panel as usize;
        if p >= PANELS {
            return;
        }
        self.pressed[p] = pressed;
        if !pressed {
            if let Some(i) = self.active[p] {
                let step = &mut self.steps[i];
                if !step.released && step.end > time + WINDOW {
                    step.released = true;
                    step.release_time = time;
                    step.score = 0;
                    self.score.end_streak();
                }
            }
            return;
        }

        let earliest = &self.earliest;
        let Some((i, step)) = self
            .steps
            .iter_mut()
            .enumerate()
            .skip(self.next)
            .take_while(|(i, s)| earliest[*i] - time <= WINDOW && time <= s.end + WINDOW)
            .filter(|(_, s)| !s.hit && s.panel == panel && (time - s.begin).abs() <= WINDOW)
            .min_by(|(_, a), (_, b)| (time - a.begin).abs().total_cmp(&(time - b.begin).abs()))
        else {
            return;
        };
        step.hit = true;
        if step.mine {
            self.score.hit_mine(penalty);
        } else {
            step.error = step.begin - time;
            step.score = points(step.error);
            self.score.streak += 1;
            self.score.longest = self.score.longest.max(self.score.streak);
        }
        self.active[p] = Some(i);
    }

    pub fn update(&mut self, time: f64, penalty: bool) -> i32 {
        self.advance(time);
        for step in self
            .steps
            .iter_mut()
            .skip(self.next)
            // Only end times are ordered. An old hold can precede a mine.
            .take_while(|s| s.end <= time + WINDOW)
        {
            if !step.hit
                && step.mine
                && self.pressed.get(step.panel as usize) == Some(&true)
                && step.begin >= time - WINDOW
            {
                step.hit = true;
                self.score.hit_mine(penalty);
            }
        }
        if self.score.streak >= self.score.milestone + 10 {
            self.score.milestone += 10;
            return self.score.milestone;
        }
        0
    }
}

// Coordinate calculations below mirror the single-precision dance shader.
const PAST: f32 = -0.3;
const FUTURE: f32 = 2.0;
const ARROW_SIZE: f32 = 0.4;

fn y(t: f64) -> f32 {
    12.0 * (t as f32 - PAST) / (FUTURE - PAST)
}

pub fn layout(mode: &str) -> Layout {
    let order: &[i8] = match mode {
        "dance-single" => &[0, 1, 2, 3],
        "pump-single" | "ez2-single" | "para-single" => &[0, 1, 3, 4, 2],
        "dance-solo" => &[0, 2, 3, 5, 1, 4],
        "ez2-real" => &[0, 2, 4, 6, 1, 5, 3],
        "dance-double" | "dance-couple" => &[0, 3, 4, 7, 1, 6, 2, 5],
        // The original ten-panel modes use the eight-arrow atlas.
        "pump-double" | "pump-couple" | "ez2-double" => &[0, 3, 4, 7, 1, 6, 2, 5, -1, -1],
        _ => &[],
    };
    let panels = order.len() as u32;
    let scale = 1.0 / panels.max(1) as f32 * 8.0;
    let center = 0.5 * panels as f32;
    Layout {
        panels,
        scale,
        x: std::array::from_fn(|i| scale * (-center + f32::from(*order.get(i).unwrap_or(&-1)) + 0.5)),
        cursor: y(0.0),
        width: center * scale,
    }
}

pub fn beats(time: f64, times: &[f64], out: &mut Vec<Beat>) {
    out.clear();
    visit_beats(time, times, 0, |beat| out.push(beat));
}

fn visit_beats(time: f64, times: &[f64], first: usize, mut emit: impl FnMut(Beat)) {
    let mut texture = crate::instrument::beat_texture(first, -0.25);
    for beat in &times[first..] {
        let t = beat - time;
        let alpha = (1.0 - t / f64::from(FUTURE)).clamp(0.0, 1.0) as f32;
        emit(Beat {
            y: y(t),
            alpha: alpha.powf(0.8),
            texture,
        });
        // Include the first vertex pair beyond the horizon to finish the strip.
        if t.is_nan() || t >= f64::from(FUTURE) {
            break;
        }
        texture -= 0.25;
    }
}

impl Dance {
    pub fn arrows(&self, time: f64, layout: &Layout, out: &mut Vec<Arrow>) {
        out.clear();
        let Ok(()) = self.visit_arrows(time, layout, |_, arrow| {
            out.push(arrow);
            Ok::<_, std::convert::Infallible>(())
        });
    }

    fn visit_arrows<E>(
        &self,
        time: f64,
        layout: &Layout,
        mut emit: impl FnMut(&Step, Arrow) -> Result<(), E>,
    ) -> Result<(), E> {
        if time.is_nan() {
            return Ok(());
        }
        let first = self.steps.partition_point(|s| s.end - time < f64::from(PAST));
        for (index, step) in self.steps.iter().enumerate().skip(first) {
            if self.earliest[index] - time > f64::from(FUTURE) {
                break;
            }
            let begin = step.begin - time;
            let end = step.end - time;
            if begin > f64::from(FUTURE) {
                continue;
            }
            let Some(&x) = layout.x.get(step.panel as usize) else {
                continue;
            };
            let mut head = y(begin);
            let mut tail = y(end);
            let mut length = 0.0;
            let kind = if tail - head > ARROW_SIZE {
                if step.hit && !step.released {
                    head = layout.cursor.max(head);
                    tail = layout.cursor.max(tail);
                }
                if step.released {
                    head = y(step.release_time - time);
                }
                length = (tail - head) / layout.scale;
                2
            } else if step.mine {
                if step.hit {
                    head = layout.cursor;
                }
                3
            } else {
                1
            };
            emit(
                step,
                Arrow {
                    index,
                    x,
                    y: head,
                    kind,
                    middle: (length - ARROW_SIZE).max(ARROW_SIZE),
                    length,
                    glow: step.hit && (step.released || end.abs() < WINDOW),
                    holding: !step.released && begin < end,
                },
            )?;
        }
        Ok(())
    }
}
