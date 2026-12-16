//! Dance chart clock, panel state and scoring. Chart time freezes during stops.
#[cfg(test)]
mod tests;
mod track;
pub use track::{Lane, lane, ordered_steps};
mod session;
pub use session::{Session, session};
mod view;
pub use view::{View, beat_strip, icon, new_view, tail};

#[allow(unsafe_code)] // Only the generated CXX bindings.
#[cxx::bridge(namespace = "dance")]
mod native {
    extern "C++" {
        include!("performous-core/src/textures.rs.h");
        #[namespace = "textures"]
        type Vertex = crate::textures::ffi::Vertex;
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type DanceNote = crate::display::ffi::DanceNote;
        include!("performous-core/src/graph.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[namespace = ""]
        type Window = crate::graph::ffi::Window;
        #[namespace = ""]
        type Texture = crate::graph::ffi::Texture;
    }
    #[derive(Clone, Copy, Default)]
    struct Step {
        begin: f64,
        end: f64,
        panel: u32,
        mine: bool,
        hit: bool,
        released: bool,
        release_time: f64,
        error: f64,
        score: i32,
    }

    struct SpriteDraw {
        block: DanceNote,
        first: [i32; 2],
        counts: [i32; 2],
    }
    // SAFETY: the painter consumes both slices on the display thread.
    // The sort permutes a uniquely borrowed slice of plain step records.
    unsafe extern "C++" {
        include!("instruments.hh");
        fn sort_steps(steps: &mut [Step]) -> Result<()>;
        fn sprites(
            self: &Painter,
            window: Pin<&mut Window>,
            texture: &Texture,
            draws: &[SpriteDraw],
            vertices: &[Vertex],
        ) -> Result<()>;
    }
}

pub mod ffi {
    pub use super::native::{DanceNote, Painter, Step, Texture, Vertex, Window, sort_steps};
    pub use crate::{
        charts::ffi::{DanceTracks, Steps},
        display::ffi::Matrix,
        input::ffi::Claim,
        instrument::{
            Artwork, Overlay, Tracks,
            ffi::{EventBatch, Panel, Participation},
        },
        recording::Recorder,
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

    pub struct Sprite {
        pub block: DanceNote,
        pub icon: Icon,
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

    pub struct RenderedArrow {
        pub sprite: Sprite,
        pub has_tail: bool,
        pub tail_index: usize,
        pub translate_rank: bool,
        pub feedback: Feedback,
    }
    #[derive(Default)]
    pub struct Scene {
        pub beats: Vec<Vertex>,
        pub cursors: Vec<Sprite>,
        pub notes: Vec<RenderedArrow>,
        pub tails: Vec<Tail>,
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

use ffi::{Arrow, Beat, Frame, Layout, Score, Step, Stop};

const WINDOW: f64 = 0.15;
const PANELS: usize = 10;

pub fn accuracy(error: f64) -> f64 {
    1.0 - error.abs() / WINDOW
}

pub fn points(error: f64) -> i32 {
    let a = accuracy(error);
    for (threshold, score) in [
        (0.9, 50),
        (0.8, 40),
        (0.7, 30),
        (0.6, 20),
        (0.4, 15),
        (0.2, 10),
    ] {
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
    earliest: Vec<f64>,
    next: usize,
    active: [Option<usize>; PANELS],
    pressed: [bool; PANELS],
    score: Score,
}

pub fn player(tracks: &crate::charts::ffi::DanceTracks) -> Box<Dance> {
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

pub fn playable(chart: &crate::charts::ffi::Steps) -> Vec<Step> {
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

impl Dance {
    pub fn set_steps(&mut self, mut steps: Vec<Step>) {
        // Keep equal-end notes in the order supplied by the renderer.
        steps.sort_by(|a, b| a.end.total_cmp(&b.end));
        // Steps are in end order. A long hold can start before many shorter
        // notes, so the first future tap alone cannot terminate a hit search.
        self.earliest.resize(steps.len(), f64::INFINITY);
        let mut earliest = f64::INFINITY;
        for (start, step) in self.earliest.iter_mut().zip(&steps).rev() {
            earliest = earliest.min(step.begin);
            *start = earliest;
        }
        self.steps = steps;
        self.next = 0;
        self.active.fill(None);
    }

    pub fn reset_score(&mut self) {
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
        if self.steps.is_empty() {
            1.0
        } else {
            10000.0 / (50.0 * self.steps.len() as f64)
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
        let was_stopped = self.stopped;
        let (time, stopped) = self.resolve_stops(song_time);
        self.stopped = stopped;
        let first = self.next;
        while let Some(step) = self.steps.get_mut(self.next) {
            if time.is_nan() || time <= step.end + WINDOW {
                break;
            }
            if step.hit {
                if !step.mine {
                    self.score.points += f64::from(step.score);
                }
                if !step.released {
                    step.released = true;
                    step.release_time = time;
                }
            } else if !step.mine {
                self.score.streak = 0;
            }
            self.next += 1;
        }
        Frame {
            time,
            stopped: self.stopped && !was_stopped,
            passed: self.next - first,
        }
    }

    pub fn input(&mut self, time: f64, panel: u32, pressed: bool, penalty: bool) {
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
                    self.score.streak = 0;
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
            if penalty {
                self.score.points -= 50.0;
            }
            self.score.streak = 0;
        } else {
            step.error = step.begin - time;
            step.score = points(step.error);
            self.score.streak += 1;
            self.score.longest = self.score.longest.max(self.score.streak);
        }
        self.active[p] = Some(i);
    }

    pub fn update(&mut self, time: f64, penalty: bool) -> i32 {
        for step in self
            .steps
            .iter_mut()
            .skip(self.next)
            .take_while(|s| s.end <= time + WINDOW && time <= s.begin + WINDOW)
        {
            if !step.hit
                && step.mine
                && self.pressed.get(step.panel as usize) == Some(&true)
                && step.begin >= time - WINDOW
                && step.end <= time + WINDOW
            {
                step.hit = true;
                if penalty {
                    self.score.points -= 50.0;
                }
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
        x: std::array::from_fn(|i| {
            scale * (-center + f32::from(*order.get(i).unwrap_or(&-1)) + 0.5)
        }),
        cursor: y(0.0),
        width: center * scale,
    }
}

pub fn beats(time: f64, times: &[f64], out: &mut Vec<Beat>) {
    out.clear();
    visit_beats(time, times, |beat| out.push(beat));
}

fn visit_beats(time: f64, times: &[f64], mut emit: impl FnMut(Beat)) {
    let mut texture = 0.0;
    for beat in times {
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
        self.visit_arrows(time, layout, |_, arrow| out.push(arrow));
    }

    fn visit_arrows(&self, time: f64, layout: &Layout, mut emit: impl FnMut(&Step, Arrow)) {
        if time.is_nan() {
            return;
        }
        let first = self
            .steps
            .partition_point(|s| s.end - time < f64::from(PAST));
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
            );
        }
    }
}
