//! Dance pad lights, arrow strips and the transient judgement above each hit.
use super::types::{Arrow, DanceNote, Feedback, Icon, Layout, Run, Scene, Step, Tail, Vertex};
use super::{ARROW_SIZE, Dance, PANELS, points};
use crate::animation::Animation;
use crate::display::dance_note;

pub struct View {
    pressed: [Animation; PANELS],
    hits: Vec<Animation>,
}

pub(crate) fn new_view() -> Box<View> {
    Box::new(View {
        pressed: std::array::from_fn(|_| Animation::new(0., 4.)),
        hits: Vec::new(),
    })
}

impl Scene {
    // Indices are local to the vertex slice uploaded for one texture run.
    // A judgement uses a different shader and must precede the next arrow.
    pub(super) fn push(
        &mut self,
        block: DanceNote,
        panel: i32,
        hold: Option<&Arrow>,
        feedback: Feedback,
        translate_rank: bool,
    ) -> Result<(), &'static str> {
        if self
            .runs
            .last()
            .is_none_or(|run| run.kind != block.kind || !run.feedback.label.is_empty())
        {
            self.runs.push(Run {
                kind: block.kind,
                draws: self.draws.len()..self.draws.len(),
                vertices: self.vertices.len()..self.vertices.len(),
                feedback: Feedback::default(),
                translate_rank: false,
            });
        }
        let run = self.runs.last_mut().unwrap();
        let start = run.vertices.len();
        self.vertices.extend_from_slice(&icon(panel, block.kind == 2).vertices);
        if let Some(arrow) = hold {
            self.vertices.extend_from_slice(&tail(panel, arrow).vertices);
        }
        run.vertices.end = self.vertices.len();
        i32::try_from(run.vertices.len()).map_err(|_| "Too many dance vertices")?;
        self.draws.push(crate::graph::types::SpriteDraw {
            block,
            first: [start as i32, start as i32 + 4],
            counts: [4, if hold.is_some() { 6 } else { 0 }],
        });
        run.draws.end = self.draws.len();
        if !feedback.label.is_empty() {
            run.feedback = feedback;
            run.translate_rank = translate_rank;
        }
        Ok(())
    }
}

impl View {
    /// Arrows, the beat strip and cursor uniforms use chart time. Glow
    /// animations keep advancing on the wall clock during a chart stop.
    pub(super) fn prepare(
        &mut self,
        game: &Dance,
        song_time: f64,
        layout: &Layout,
        beats: &[f64],
        scene: &mut Scene,
    ) -> Result<(), &'static str> {
        let time = game.chart_time(song_time);
        // A beat half a second behind the cursor is above the pad.
        let first = crate::instrument::first_beat(beats, time - 0.5);
        strip_from(time, beats, first, layout, &mut scene.beats);
        scene.vertices.clear();
        scene.draws.clear();
        scene.runs.clear();
        for (i, &x) in layout.x.iter().take(layout.panels as usize).enumerate() {
            let block = dance_note(0, self.brightness(i as u32), time, layout.scale, x, layout.cursor);
            scene.push(block, i as i32, None, Feedback::default(), false)?;
        }
        game.visit_arrows(time, layout, |step, arrow| {
            let feedback = self.feedback(step, &arrow, layout.scale);
            let hold = arrow.kind == 2;
            let panel = if step.mine && !hold { -1 } else { step.panel as i32 };
            let block = dance_note(arrow.kind, feedback.glow, time, layout.scale, arrow.x, arrow.y);
            scene.push(
                block,
                panel,
                (hold && arrow.length > 0.).then_some(&arrow),
                feedback,
                step.score != 0 && !arrow.holding,
            )
        })
    }

    pub(crate) fn reset_hits(&mut self, count: usize) {
        self.hits.clear();
        self.hits.resize(count, Animation::new(0., 5.));
    }

    pub fn light(&mut self, panel: u32, down: bool) {
        if let Some(pad) = self.pressed.get_mut(panel as usize) {
            if down {
                pad.restart(1.);
            } else {
                pad.set_target(0.);
            }
        }
    }

    pub fn brightness(&self, panel: u32) -> f32 {
        self.pressed.get(panel as usize).map_or(0., |v| v.get() as f32)
    }

    pub fn feedback(&mut self, step: &Step, arrow: &Arrow, scale: f32) -> Feedback {
        let Some(hit) = self.hits.get_mut(arrow.index) else {
            return Feedback::default();
        };
        if arrow.glow && hit.target() == 0. {
            if step.mine {
                hit.set_rate(1.);
            }
            hit.set_target(1.);
        }
        let glow = hit.get();
        let mut result = Feedback {
            glow: glow as f32,
            ..Feedback::default()
        };
        if step.mine || !step.hit {
            return result;
        }
        let (level, alpha) = if arrow.holding {
            result.label = "HOLD";
            (1., 1.)
        } else if glow > 0. {
            result.label = if step.score == 0 { "FAIL!" } else { rank(step.error) };
            (glow, 1. - glow)
        } else {
            return result;
        };
        let width = f64::from(scale) * 0.6 * f64::from(ARROW_SIZE) * (3. + level);
        result.depth = 0.5 * level as f32;
        result.alpha = alpha.sqrt() as f32;
        result.width = width as f32;
        result.height = (width / 2.) as f32;
        result
    }
}

fn rank(error: f64) -> &'static str {
    match (points(error), error < 0.) {
        (50, _) => "Perfect!",
        (40, true) => "Excellent!-",
        (40, false) => "-Excellent!",
        (30, true) => "Great!-",
        (30, false) => "-Great!",
        (20, true) => " Good!- ",
        (20, false) => " -Good! ",
        (15, true) => "  OK!-  ",
        (15, false) => "  -OK!  ",
        (10, true) => "Late!-",
        (10, false) => "-Early!",
        _ => "Way off!",
    }
}

fn vertex(x: f32, y: f32, u: f32, v: f32) -> Vertex {
    Vertex {
        position: [x, y, 0.],
        uv: [u, v],
        normal: [0.; 3],
        color: [1.; 4],
    }
}

fn pair(panel: i32, y: f32, v: f32) -> [Vertex; 2] {
    let (left, right) = if panel < 0 {
        (0., 1.)
    } else {
        (panel as f32 / 8., (panel as f32 + 1.) / 8.)
    };
    [vertex(-ARROW_SIZE, y, left, v), vertex(ARROW_SIZE, y, right, v)]
}

pub fn icon(panel: i32, hold: bool) -> Icon {
    let [a, b] = pair(panel, -ARROW_SIZE, 0.);
    let [c, d] = pair(panel, ARROW_SIZE, if hold { 1. / 3. } else { 1. });
    Icon { vertices: [a, b, c, d] }
}

pub fn tail(panel: i32, arrow: &Arrow) -> Tail {
    let [a, b] = pair(panel, ARROW_SIZE, 1. / 3.);
    let [c, d] = pair(panel, arrow.middle, 2. / 3.);
    let [e, f] = pair(panel, arrow.length, 1.);
    Tail {
        vertices: [a, b, c, d, e, f],
    }
}

#[cfg(test)]
fn beat_strip(time: f64, times: &[f64], layout: &Layout, out: &mut Vec<Vertex>) {
    strip_from(time, times, 0, layout, out);
}

fn strip_from(time: f64, times: &[f64], first: usize, layout: &Layout, out: &mut Vec<Vertex>) {
    out.clear();
    super::visit_beats(time, times, first, |beat| {
        for (x, u) in [(-layout.width, 0.), (layout.width, 1.)] {
            let mut p = vertex(x, beat.y, u, beat.texture);
            p.color[3] = beat.alpha;
            p.normal[1] = 1.;
            out.push(p);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;

    fn arrow() -> Arrow {
        Arrow {
            index: 0,
            x: 0.,
            y: 0.,
            kind: 1,
            middle: 0.4,
            length: 2.,
            glow: true,
            holding: false,
        }
    }

    #[test]
    fn scrolling_lane_keeps_the_crossing_row_and_original_texture_phase() {
        let layout = crate::dance::layout("dance-single");
        let game = crate::dance::new_dance(Vec::new());
        let mut view = new_view();
        let mut scene = Scene::default();
        let mut all = Vec::new();
        let beats: Vec<f64> = (0..4096).map(|i| f64::from(i) * 0.25).collect();
        for time in [990.52, 1.5, 0., -3., 122.0, 1100.] {
            beat_strip(time, &beats, &layout, &mut all);
            view.prepare(&game, time, &layout, &beats, &mut scene).unwrap();
            let strip = &scene.beats;
            assert!(strip.len() <= 26);
            let offset = all.len() - strip.len();
            assert_eq!(offset % 2, 0);
            if offset > 0 {
                assert!(all[..offset + 2].iter().all(|v| v.position[1] < 0.));
            }
            for (a, b) in strip.iter().zip(&all[offset..]) {
                assert_eq!(a.position.map(f32::to_bits), b.position.map(f32::to_bits));
                assert_eq!(a.uv.map(f32::to_bits), b.uv.map(f32::to_bits));
                assert_eq!(a.color.map(f32::to_bits), b.color.map(f32::to_bits));
            }
        }
    }

    #[test]
    fn frame_orders_cursor_icons_mines_and_holds_on_the_stopped_clock() {
        use crate::dance::{
            layout, new_dance,
            types::{Scene, Stop},
        };
        WALL.set(0);
        let mut game = new_dance(vec![Stop { time: 1., duration: 1. }]);
        game.set_steps(vec![
            Step {
                begin: 1.,
                end: 1.,
                panel: 0,
                hit: true,
                score: 50,
                ..Default::default()
            },
            Step {
                begin: 1.2,
                end: 1.2,
                panel: 1,
                mine: true,
                ..Default::default()
            },
            Step {
                begin: 0.9,
                end: 2.,
                panel: 2,
                hit: true,
                ..Default::default()
            },
        ]);
        let mut view = new_view();
        view.reset_hits(3);
        view.light(2, true);
        let mut scene = Scene::default();
        let layout = layout("dance-single");
        view.prepare(&game, 1.25, &layout, &[0., 1., 2.], &mut scene).unwrap();
        assert_eq!(scene.runs[0].draws.len(), 4);
        assert_eq!(scene.draws[2].block.glow, 1.);
        assert_eq!(scene.draws[2].block.position, [layout.x[2], layout.cursor]);
        assert_eq!(scene.draws[2].block.clock, 1.);
        assert_eq!(scene.draws.len(), 7);
        assert_eq!(scene.draws[4].block.kind, 1);
        assert_eq!(scene.draws[5].block.kind, 3);
        assert_eq!(scene.vertices[scene.runs[2].vertices.start + 1].uv[0], 1.);
        assert_eq!(scene.draws[6].block.kind, 2);
        assert_eq!(scene.runs[3].feedback.label, "HOLD");
        assert!(!scene.runs[3].translate_rank);
        assert_eq!(scene.draws[6].counts, [4, 6]);
        assert_eq!(scene.runs[3].vertices.len(), 10);
        let addr = scene.vertices.as_ptr();
        WALL.set(100_000_000);
        view.prepare(&game, 1.75, &layout, &[0., 1., 2.], &mut scene).unwrap();
        assert_eq!(scene.vertices.as_ptr(), addr);
        assert_eq!(scene.draws[4].block.clock, 1.);
        assert_eq!(scene.runs[1].feedback.label, "Perfect!");
        assert!(scene.runs[1].translate_rank);
        assert_eq!(scene.runs[3].vertices.len(), 10);
        view.prepare(&game, 6., &layout, &[], &mut scene).unwrap();
        assert_eq!(scene.runs[0].draws.len(), 4);
        assert_eq!(scene.runs.len(), 1);
        assert_eq!(scene.vertices.len(), 16);
    }

    #[test]
    fn pad_press_glow_hold_and_mine_advance_at_their_individual_rates() {
        WALL.set(0);
        let mut view = new_view();
        view.reset_hits(1);
        view.light(2, true);
        let mut note = Step {
            hit: true,
            score: 40,
            error: -0.02,
            ..Default::default()
        };
        let mut arrow = arrow();
        assert_eq!(view.feedback(&note, &arrow, 2.).glow, 0.);
        WALL.set(100_000_000);
        assert_eq!(view.brightness(2), 0.6);
        let feedback = view.feedback(&note, &arrow, 2.);
        assert_eq!(feedback.glow, 0.5);
        assert_eq!(feedback.label, "Excellent!-");
        assert_eq!(feedback.depth, 0.25);
        assert_eq!(feedback.alpha, 0.5f64.sqrt() as f32);
        assert_eq!(feedback.width, (2. * 0.6 * f64::from(ARROW_SIZE) * 3.5) as f32);
        arrow.holding = true;
        let hold = view.feedback(&note, &arrow, 2.);
        assert_eq!((hold.label, hold.depth, hold.alpha), ("HOLD", 0.5, 1.));
        view.reset_hits(1);
        note.mine = true;
        assert_eq!(view.feedback(&note, &arrow, 1.).glow, 0.);
        WALL.set(300_000_000);
        let mine = view.feedback(&note, &arrow, 1.);
        assert_eq!((mine.glow, mine.label), (0.2, ""));
        assert_eq!(view.brightness(2), 0.);
    }

    #[test]
    fn rank_spaces_and_minus_signs_are_part_of_the_translation_keys() {
        for (error, early, late) in [
            (0.01, "Perfect!", "Perfect!"),
            (0.02, "-Excellent!", "Excellent!-"),
            (0.04, "-Great!", "Great!-"),
            (0.05, " -Good! ", " Good!- "),
            (0.08, "  -OK!  ", "  OK!-  "),
            (0.11, "-Early!", "Late!-"),
            (0.14, "Way off!", "Way off!"),
        ] {
            assert_eq!(rank(error), early);
            assert_eq!(rank(-error), late);
        }
    }

    #[test]
    fn mine_and_hold_texture_strips_preserve_the_eight_arrow_atlas() {
        let v = icon(-1, false).vertices;
        assert_eq!(v[0].uv, [0., 0.]);
        assert_eq!(v[3].uv, [1., 1.]);
        let head = icon(9, true);
        let body = tail(9, &arrow());
        assert_eq!(head.vertices[0].uv, [1.125, 0.]);
        assert_eq!(head.vertices[2].uv, body.vertices[0].uv);
        assert_eq!(head.vertices[3].position, body.vertices[1].position);
        assert_eq!(body.vertices[5].uv, [1.25, 1.]);
        assert_eq!(body.vertices[5].position, [0.4, 2., 0.]);
    }
}
