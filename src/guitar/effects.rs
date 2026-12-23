//! Instrument renderer state. Reads advance animations in draw order, including
//! the second read when a kick or a timing marker reaches its target.
use super::{
    Guitar, TailRow, WINDOW, fret_alpha, fret_y, head,
    types::{DrumFill, RenderedFret, Tint, Vertex},
};

use crate::animation::Animation;

pub struct Effects {
    hits: Vec<[Animation; 5]>,
    pressed: [Animation; 10],
    flames: [Vec<Animation>; 5],
    error: Animation,
    flash: Animation,
    fade: Animation,
    jump: Animation,
    sum: [f32; 4],
    glow: [f32; 4],
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            hits: Vec::new(),
            pressed: std::array::from_fn(|_| Animation::new(0., 5.)),
            flames: std::array::from_fn(|_| Vec::new()),
            error: Animation::new(0., 2.),
            flash: Animation::new(0., 4.),
            fade: Animation::new(0., 0.333),
            jump: Animation::new(0., 12.),
            sum: [0.; 4],
            glow: [0.; 4],
        }
    }
}

pub fn fret_x(fret: u32, drums: bool, lefty: bool) -> f32 {
    let x = -2. + fret as f32 - if drums { 0.5 } else { 0. };
    if lefty { -x } else { x }
}

pub fn fret_color(fret: u32, drums: bool) -> Tint {
    let index = match (drums, fret) {
        (true, 0) => 4,
        (true, 4) => 0,
        _ => fret,
    };
    let channels = match index {
        0 => [0., 0.9, 0., 1.],
        1 => [0.9, 0., 0., 1.],
        2 => [0.9, 0.9, 0., 1.],
        3 => [0., 0., 1., 1.],
        4 => [0.9, 0.4, 0., 1.],
        _ => [0.; 4],
    };
    Tint { channels }
}

impl Guitar {
    fn colorize(&self, mut c: Tint, time: f64) -> Tint {
        if self
            .solos()
            .iter()
            .any(|span| time >= span.begin && time <= span.end)
        {
            c.channels = [0.2, 0.9, 0.2, 1.];
        }
        let power = self.starpower() as f32;
        if power < 0.001 {
            return c;
        }
        let f = power.sqrt().sqrt();
        for (out, god) in c.channels.iter_mut().zip([0.5, 0.5, 1.]) {
            *out = god * f + *out * (1. - f);
        }
        c
    }

    pub fn fret_tint(&self, fret: u32, time: f64) -> Tint {
        self.colorize(fret_color(fret, self.mode.drums), time)
    }

    pub fn neck_strip(&self, time: f64, beats: &[f64], out: &mut Vec<Vertex>) {
        self.neck_strip_from(time, beats, 0, out);
    }

    pub(crate) fn neck_strip_from(
        &self,
        time: f64,
        beats: &[f64],
        first: usize,
        out: &mut Vec<Vertex>,
    ) {
        out.clear();
        let width = if self.mode.drums { 2. } else { 2.5 };
        super::neck::visit_beats(time, beats, first, |beat| {
            let [r, g, b, a] = self
                .colorize(
                    Tint {
                        channels: [1., 1., 1., beat.alpha],
                    },
                    beat.time,
                )
                .channels;
            for (x, u) in [(-width, 0.), (width, 1.)] {
                out.push(Vertex {
                    position: [x, beat.y, 0.],
                    uv: [u, beat.texture],
                    normal: [0., 1., 0.],
                    color: [r * a, g * a, b * a, a],
                });
            }
        });
    }
}

impl Effects {
    pub fn flash_button(&self, button: u32) {
        if let Some(light) = self.pressed.get(button as usize) {
            light.value.set(1.);
        }
    }

    pub fn hold_buttons(&mut self, engine: &Guitar) {
        for (i, light) in self.pressed.iter_mut().enumerate() {
            light.target = f64::from(engine.pressed(i as u32));
        }
    }

    pub fn brightness(&self, button: u32) -> f32 {
        self.pressed
            .get(button as usize)
            .map_or(0., |light| light.get() as f32)
    }

    pub fn kick(&mut self) {
        self.jump.target = 1.;
    }

    pub fn jump(&mut self) -> f32 {
        let v = self.jump.get() as f32;
        if v == 1. {
            self.jump.target = 0.;
        }
        if v > 0. {
            (-self.jump.get() * f64::from(0.01f32)) as f32
        } else {
            0.
        }
    }

    pub fn ignite(&mut self, fret: u32) {
        if let Some(lane) = self.flames.get_mut(fret as usize) {
            let mut flame = Animation::new(0., 6.);
            flame.target = 1.;
            lane.push(flame);
        }
    }

    pub(crate) fn draw_flames<E>(
        &mut self,
        drums: bool,
        lefty: bool,
        out: &mut Vec<Vertex>,
        mut power: impl FnMut() -> bool,
        mut draw: impl FnMut(bool, &[Vertex]) -> Result<(), E>,
    ) -> Result<(), E> {
        out.clear();
        let mut active = false;
        for fret in 0..5 {
            // Power is animated. Read it at each original fret boundary so
            // an expiry mid-frame switches texture at the same fret.
            let powered = !(drums && fret == 0) && power();
            if powered != active && !out.is_empty() {
                draw(active, out)?;
                out.clear();
            }
            active = powered;
            self.append_flames(fret, drums, lefty, out);
        }
        if !out.is_empty() {
            draw(active, out)?;
        }
        Ok(())
    }

    pub fn flames(&mut self, fret: u32, drums: bool, lefty: bool, out: &mut Vec<Vertex>) {
        out.clear();
        self.append_flames(fret, drums, lefty, out);
    }

    fn append_flames(&mut self, fret: u32, drums: bool, lefty: bool, out: &mut Vec<Vertex>) {
        let Some(lane) = self.flames.get_mut(fret as usize) else {
            return;
        };
        if drums && fret == 0 {
            lane.clear();
            return;
        }
        let x = fret_x(fret, drums, lefty);
        lane.retain(|flame| {
            let f = flame.get() as f32;
            if f == 1. {
                return false;
            }
            let vertex = |dx, z, u, v| Vertex {
                position: [x + dx, fret_y(0.), z],
                uv: [u, v],
                normal: [0.; 3],
                color: [1., 1., 1., 1. - f],
            };
            let z = f * 4. * 0.5;
            crate::textures::append_quad(
                out,
                [
                    vertex(-0.5, 0., 0., 1.),
                    vertex(0.5, 0., 1., 1.),
                    vertex(-0.5, z, 0., 0.),
                    vertex(0.5, z, 1., 0.),
                ],
            );
            true
        });
    }

    pub fn timing(&mut self, error: f64) {
        let normalized = error / WINDOW;
        self.error.step(normalized);
        self.fade.value.set(1.);
        if normalized.abs() < f64::from(0.10f32) {
            self.flash.value.set(1.);
        }
    }

    pub fn meter(&mut self, out: &mut Vec<Vertex>) {
        out.clear();
        let alpha = self.fade.get() as f32;
        let bg = self.flash.get() as f32;
        let y = fret_y(0.);
        let x = -2.5 - 0.12;
        let mut strip = |a: f32, b: f32, color: [f32; 4]| {
            let vertex = |x, dy| Vertex {
                position: [x, y + dy, 0.],
                uv: [0.; 2],
                normal: [0.; 3],
                color,
            };
            crate::textures::append_quad(
                out,
                [
                    vertex(x - 0.12, a),
                    vertex(x, a),
                    vertex(x - 0.12, b),
                    vertex(x, b),
                ],
            );
        };
        strip(1.5, -1.5, [bg, bg, bg, 0.6 * alpha]);
        let error = self.error.get() as f32;
        if error != 0. {
            if self.error.get() == self.error.target {
                self.error.target = 0.;
            }
            if error > 0. {
                strip(0., -1.5 * error, [0., 1., 0., alpha]);
            } else {
                strip(-1.5 * error, 0., [1., 0., 0., alpha]);
            }
        }
    }

    pub fn reset_hits(&mut self, count: usize) {
        self.hits.clear();
        let animation = Animation::new(0., 1.5);
        self.hits
            .resize(count, std::array::from_fn(|_| animation.clone()));
    }

    /// The fill is drawn first, then its bonus pad and the visible chords.
    /// The caller reuses the same output allocation across frames.
    pub fn prepare_notes(
        &mut self,
        engine: &Guitar,
        time: f64,
        joining: bool,
        out: &mut Vec<RenderedFret>,
    ) -> DrumFill {
        out.clear();
        if time.is_nan() {
            return DrumFill::default();
        }
        let mut fill = DrumFill::default();
        if let Some(span) = engine.visible_fill(time) {
            fill = DrumFill {
                visible: true,
                begin: span.begin - time,
                end: span.end - time,
            };
            if engine.is_power_fill() {
                let mut color = if f64::from(engine.state.fill_hits) >= 6. * span.length() {
                    engine.fret_tint(4, span.end)
                } else {
                    Tint {
                        channels: [0.7, 0.7, 0.7, 1.],
                    }
                };
                let head = head(fill.end, fill.end, false, 0., 0.);
                color.channels[3] = head.alpha;
                out.push(RenderedFret {
                    fret: 4,
                    begin: fill.end,
                    color,
                    head,
                    ..Default::default()
                });
            }
        }
        if self.hits.len() != engine.chords().len() {
            self.reset_hits(engine.chords().len());
        }
        engine.visit_visible(time, |note| {
            let chord = &engine.chords()[note.chord];
            let fret = note.fret;
            let event = chord.event[fret as usize];
            let glow = engine.glow(event) as f32;
            let whammy = engine.whammy(event) as f32;
            let mut color = self.note_color(engine, fret, chord.begin, glow, joining);
            let hit = glow > 0.5;
            let fade = &mut self.hits[note.chord][fret as usize];
            if hit && note.end < 0.1 && fade.get() == 0. {
                fade.target = 1.;
            }
            let animation = fade.get();
            let glow = hit || animation > 0.;
            let begin = f64::from(note.begin);
            if engine.mode.drums && fret == 0 {
                if !glow {
                    color.channels[3] = fret_alpha(note.begin);
                    out.push(RenderedFret {
                        kick: true,
                        begin,
                        color,
                        ..Default::default()
                    });
                }
                return;
            }
            let head = head(begin, f64::from(note.end), hit, animation, note.release);
            color.channels[3] = head.alpha;
            let cap = if note.tap {
                0.3_f32.max(engine.correctness() as f32)
            } else {
                0.
            };
            out.push(RenderedFret {
                fret,
                begin,
                head,
                color,
                glow,
                whammy,
                cap,
                cap_scale: (1. - animation) as f32,
                kick: false,
            });
        });
        self.finish_glow(engine);
        fill
    }

    fn note_color(
        &mut self,
        engine: &Guitar,
        fret: u32,
        begin: f64,
        glow: f32,
        joining: bool,
    ) -> Tint {
        if joining {
            return Tint {
                channels: [0.5, 0.5, 0.5, 1.],
            };
        }
        let mut c = engine.fret_tint(fret, begin);
        if glow > 0.1 {
            for (sum, value) in self.sum.iter_mut().zip(c.channels) {
                *sum += value;
            }
        }
        for v in &mut c.channels[..3] {
            *v += glow * 0.2;
        }
        c
    }

    fn finish_glow(&mut self, engine: &Guitar) {
        if self.sum[3] > 0. {
            let factor = (engine.correctness() / f64::from(self.sum[3])) as f32;
            for v in &mut self.sum {
                *v *= factor;
            }
        }
        // glmath::mix promotes the f32 blend to double before subtracting
        // it from one, then rounds the two products separately to f32.
        let blend = 0.05_f32;
        for (old, new) in self.glow.iter_mut().zip(self.sum) {
            let faded = ((1. - f64::from(blend)) * f64::from(*old)) as f32;
            *old = faded + blend * new;
        }
        self.sum = [0.; 4];
    }

    pub fn neck_glow(&self) -> Tint {
        Tint {
            channels: self.glow,
        }
    }
}

pub fn bar(time: f64, half: f32, out: &mut Vec<Vertex>) {
    out.clear();
    for dt in [half, -half] {
        let y = fret_y((time + f64::from(dt)) as f32);
        for x in [-2.5, 2.5] {
            out.push(Vertex {
                position: [x, y, 0.],
                uv: [0.; 2],
                normal: [0., 1., 0.],
                color: [1.; 4],
            });
        }
    }
}

pub fn tail_strip(x: f32, rows: &[TailRow], color: Tint, whammy: f32, out: &mut Vec<Vertex>) {
    out.clear();
    append_tail_strip(x, rows, color, whammy, out);
}

pub(crate) fn append_tail_strip(
    x: f32,
    rows: &[TailRow],
    color: Tint,
    whammy: f32,
    out: &mut Vec<Vertex>,
) {
    for row in rows {
        let mut center = x;
        let mut dz = 0.;
        if row.shake {
            let angle = f64::from(row.y * whammy);
            center =
                (f64::from(x) + f64::from(0.2f32) * (angle.cos() + f64::from(row.noise[0]))) as f32;
            dz = (f64::from(0.1f32) * (angle.sin() + f64::from(row.noise[1]))) as f32;
        }
        let mut color = color.channels;
        color[3] = row.alpha;
        for (px, z, u) in [(center - 0.5, 0.1 + dz, 0.), (center + 0.5, 0.1 - dz, 1.)] {
            out.push(Vertex {
                position: [px, row.y, z],
                uv: [u, row.texture],
                normal: [0.; 3],
                color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{animation::WALL, guitar::Mode};

    #[test]
    fn rendering_and_mixing_cannot_advance_sustain_scoring() {
        use crate::guitar::types::{Chord, Settings};
        let run = |draws| {
            WALL.set(0);
            let mut game = Guitar::new(Mode::default());
            game.chart.chords.push(Chord {
                end: 2.,
                ends: [2.; 5],
                polyphony: 1,
                fret: [true, false, false, false, false],
                tappable: true,
                ..Default::default()
            });
            game.begin_frame(0.);
            game.record_hit(0);
            game.correctness_target = 0.;
            game.power = 1.;
            game.hits[0].whammy = 0.04;
            let mut notes = Vec::new();
            let mut fx = Effects::default();
            for draw in 1..=draws {
                WALL.set(draw * 100_000_000);
                fx.prepare_notes(&game, 0., false, &mut notes);
                assert_eq!(notes[0].cap, 1.);
                assert_eq!(notes[0].whammy, 0.04);
                assert_eq!(game.correctness(), 1.);
                assert_eq!(game.starpower(), 1.);
            }
            game.begin_frame(0.1);
            assert_eq!(game.correctness(), 0.5);
            assert_eq!(game.starpower(), 0.99);
            game.update(0.1, Settings::default());
            (game.state.score, game.state.meter)
        };
        assert_eq!(run(0), (2.5, 5.));
        assert_eq!(run(20), run(0));
    }

    #[test]
    fn hit_kick_disappears_and_the_other_pad_shrinks_until_track_change() {
        use super::super::types::{Chord, Settings};
        WALL.set(0);
        let mut engine = Guitar::new(Mode {
            drums: true,
            ..Default::default()
        });
        engine.chart.chords.push(Chord {
            begin: 2.,
            end: 2.,
            fret: [true, true, false, false, false],
            polyphony: 2,
            ..Default::default()
        });
        let mut fx = Effects::default();
        let mut notes = Vec::new();
        fx.reset_hits(1);
        fx.prepare_notes(&engine, 1.5, true, &mut notes);
        assert_eq!(notes.len(), 2);
        assert!(notes[0].kick);
        assert_eq!(notes[0].begin, 0.5);
        assert_eq!(notes[1].color.channels[..3], [0.5; 3]);
        engine.begin_frame(2.);
        engine.input(2., 0, 1., Settings::default());
        engine.input(2., 1, 1., Settings::default());
        fx.prepare_notes(&engine, 2., false, &mut notes);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].glow);
        assert_eq!(notes[0].head.scale, 1.);
        WALL.set(100_000_000);
        engine.begin_frame(2.1);
        fx.prepare_notes(&engine, 2.1, false, &mut notes);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].head.scale, 0.85);
        assert_eq!(notes[0].color.channels[3], 0.85);
        fx.reset_hits(1);
        fx.prepare_notes(&engine, 2.1, false, &mut notes);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[1].head.scale, 1.);
    }

    #[test]
    fn drum_fill_ends_with_the_bonus_pad_except_at_a_big_rock_ending() {
        use super::super::types::Span;
        WALL.set(0);
        let mut engine = Guitar::new(Mode {
            drums: true,
            ..Default::default()
        });
        engine.chart.fills.push(Span { begin: 3., end: 5. });
        engine.fill = Some(0);
        let mut fx = Effects::default();
        let mut notes = Vec::new();
        assert!(!fx.prepare_notes(&engine, 1.49, false, &mut notes).visible);
        let fill = fx.prepare_notes(&engine, 1.5, false, &mut notes);
        assert!(fill.visible);
        assert_eq!((fill.begin, fill.end), (1.5, 3.5));
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].fret, 4);
        assert_eq!(notes[0].color.channels[..3], [0.7; 3]);
        engine.state.fill_hits = 12.;
        fx.prepare_notes(&engine, 4.5, false, &mut notes);
        assert_eq!(notes[0].color, engine.fret_tint(4, 5.));
        engine.mode.big_rock_ending = true;
        fx.prepare_notes(&engine, 4.5, false, &mut notes);
        assert!(notes.is_empty());
        assert!(
            !fx.prepare_notes(&engine, f64::NAN, false, &mut notes)
                .visible
        );
        assert!(notes.is_empty());
    }

    #[test]
    fn neck_glow_preserves_the_reference_rounding_between_frames() {
        let engine = Guitar::new(Mode::default());
        let mut fx = Effects {
            glow: [f32::from_bits(0x3e7310f3); 4],
            ..Default::default()
        };
        fx.finish_glow(&engine);
        assert_eq!(fx.neck_glow().channels, [f32::from_bits(0x3e66e9b4); 4]);
    }

    #[test]
    fn flames_are_ordered_per_fret_and_the_kick_has_no_flame() {
        WALL.set(0);
        let mut fx = Effects::default();
        let mut vertices = Vec::new();
        fx.ignite(1);
        fx.ignite(0);
        WALL.set(50_000_000);
        fx.ignite(1);
        WALL.set(100_000_000);
        fx.flames(0, true, false, &mut vertices);
        assert!(vertices.is_empty());
        fx.flames(1, true, true, &mut vertices);
        assert_eq!(vertices.len(), 12);
        assert_eq!(vertices[0].position, [1., fret_y(0.), 0.]);
        assert_eq!(vertices[5].position, [2., fret_y(0.), 1.2]);
        assert_eq!(vertices[11].position, [2., fret_y(0.), 0.6]);
        assert_eq!(vertices[11].color, [1., 1., 1., 0.7]);
        WALL.set(500_000_000);
        fx.flames(1, true, true, &mut vertices);
        assert!(vertices.is_empty());
    }

    #[test]
    fn error_indicator_returns_to_center_and_drum_jump_reverses_at_peak() {
        WALL.set(0);
        let mut fx = Effects::default();
        let mut vertices = Vec::new();
        fx.timing(0.075);
        fx.meter(&mut vertices);
        assert_eq!(vertices.len(), 12);
        assert_eq!(vertices[6].color, [0., 1., 0., 1.]);
        assert_eq!(vertices[11].position[1], fret_y(0.) - 0.75);
        fx.kick();
        WALL.set(100_000_000);
        assert_eq!(fx.jump(), -0.01);
        WALL.set(300_000_000);
        assert_eq!(fx.jump(), 0.);
        fx.meter(&mut vertices);
        assert_eq!(vertices.len(), 6);
        fx.timing(-0.005);
        fx.meter(&mut vertices);
        assert_eq!(vertices[0].color, [1., 1., 1., 0.6]);
        assert_eq!(vertices[7].color, [1., 0., 0., 1.]);
    }

    #[test]
    fn clipped_neck_preserves_solo_edges_power_and_horizon_interpolation() {
        WALL.set(0);
        let beats: Vec<f64> = (0..4096).map(|i| f64::from(i) * 0.25).collect();
        let mut full = Vec::new();
        let mut visible = Vec::new();
        for drums in [true, false] {
            let mut engine = Guitar::new(Mode {
                drums,
                ..Default::default()
            });
            engine.power = 0.25;
            engine.chart.solos.push(crate::guitar::types::Span {
                begin: 987.,
                end: 990.,
            });
            for time in [990.52, 1.5, 0., -3., 122.0, 1100.] {
                engine.neck_strip(time, &beats, &mut full);
                let first = crate::instrument::first_beat(&beats, time - 2.);
                engine.neck_strip_from(time, &beats, first, &mut visible);
                assert_eq!(visible.len() + 2 * first, full.len());
                for (a, b) in visible.iter().zip(&full[first * 2..]) {
                    assert_eq!(a.position.map(f32::to_bits), b.position.map(f32::to_bits));
                    assert_eq!(a.uv.map(f32::to_bits), b.uv.map(f32::to_bits));
                    assert_eq!(a.color.map(f32::to_bits), b.color.map(f32::to_bits));
                }
            }
        }
    }

    #[test]
    fn drums_swap_green_and_orange_and_power_preserves_opacity() {
        let mut engine = Guitar::new(Mode {
            drums: true,
            ..Default::default()
        });
        assert_eq!(engine.fret_tint(0, 0.), fret_color(4, false));
        assert_eq!(engine.fret_tint(4, 0.), fret_color(0, false));
        engine.power = 1.;
        assert_eq!(engine.fret_tint(1, 0.).channels, [0.5, 0.5, 1., 1.]);
        let mut vertices = Vec::new();
        engine.neck_strip(0., &[0., 100.], &mut vertices);
        assert_eq!(vertices.len(), 4);
        assert_eq!(vertices[0].position[0], -2.);
        assert_eq!(vertices[1].position[0], 2.);
        assert_eq!(vertices[0].color, [0.5, 0.5, 1., 1.]);
        assert_eq!(vertices[3].color, [0.; 4]);
    }
}
