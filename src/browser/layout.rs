//! Geometry for the song carousel and its instrument sprites. All offsets
//! after the animated position are in the renderer's single precision.
use super::{
    Chart, Screen,
    types::{Carousel, Cover, Covers, Icon, Icons},
};
use std::f64::consts::PI;

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let x = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub fn pulse(idle: f64, seconds: f64, beats: &[f64], controllers: bool, quarter: f64) -> f32 {
    let mut phase = 0.5 + idle / 2.0;
    if controllers || !beats.is_empty() {
        let start = usize::from(!controllers);
        let i = start + beats[start..].partition_point(|&beat| beat < seconds);
        if i > 0 && i < beats.len() && beats[i] != beats[i - 1] {
            phase = (seconds - beats[i - 1]) / (beats[i] - beats[i - 1]);
        }
    } else if quarter.is_finite() && quarter > 0.0 {
        let mut tempo = (quarter * 4.0) as f32;
        match tempo as u32 {
            0..=100 => tempo *= 2.0,
            401.. => tempo /= 4.0,
            301.. => tempo /= 3.0,
            191.. => tempo /= 2.0,
            _ => (),
        }
        if tempo > 0.0 {
            phase = 0.5 + idle / f64::from(tempo);
        }
    }
    (1.0 + (PI * phase).cos().abs().powf(10.0)) as f32
}

pub fn jukebox_cover(cover: &mut super::types::Layout, label: &super::types::Layout, height: f32) {
    cover
        .left_at(label.left())
        .top_at(label.bottom_edge(height) + 0.05)
        .fit_inside(0.15, 0.15);
}

impl Screen {
    pub fn prepare_instruments(&mut self, chart: &Chart, height: f32) {
        let mut area = crate::textures::layout(1.);
        area.fixed_height(0.09).right_at(0.45).screen_top(0.02);
        self.prepare_icons(
            chart,
            area.left(),
            area.width,
            area.top(height),
            area.bottom_edge(height),
        );
    }

    pub fn prepare_icons(&mut self, chart: &Chart, x: f32, width: f32, top: f32, bottom: f32) {
        let icons = icons(chart, x, width);
        self.sprites.clear();
        self.sprites.reserve(icons.count * 6);
        for icon in &icons.entries[..icons.count] {
            let quad = crate::textures::song_icon(icon.sprite, icon.x, top, icon.x + width, bottom);
            crate::textures::append_quad(&mut self.sprites, quad.vertices);
        }
    }

    pub fn icon_vertices(&self) -> &[crate::textures::types::Vertex] {
        &self.sprites
    }

    pub fn carousel(&self, layout: Carousel, beats: &[f64]) -> Covers {
        // The BPM fallback reads the clock again after computing the default pulse.
        let mut idle = self.timers.idle.get();
        if !layout.controllers && beats.is_empty() && layout.quarter > 0.0 {
            idle = self.timers.idle.get();
        }
        let beat = pulse(
            idle,
            layout.seconds,
            beats,
            layout.controllers,
            layout.quarter,
        );
        let selected = if self.menu == 1 {
            layout.current
        } else {
            layout.total
        };
        let mut out = covers(
            layout.current as f64,
            selected,
            layout.total,
            layout.height,
            beat,
        );
        out.queue_brightness = if self.menu == 0 { beat } else { 1.0 };
        out
    }
}

pub fn covers(
    position: f64,
    selected: usize,
    total: usize,
    height: f32,
    brightness: f32,
) -> Covers {
    let mut out = Covers::default();
    let base = position + 1.5 - 1.0;
    let shift = position - base;
    for i in -2..6 {
        let Some(index) = (base as isize).checked_add(i) else {
            continue;
        };
        if index < 0 || index as usize >= total {
            continue;
        }
        let pos = (i as f64 - shift) as f32;
        let highlight = |offset: f32| smoothstep(3.5, 0., (pos + offset).abs());
        let x = |offset| -0.2 + 0.20 * (pos + offset);
        let z = |offset| -0.5 + 0.3 * highlight(offset);
        out.entries[out.count] = Cover {
            index: index as usize,
            x: x(0.0),
            y: 0.5 * height,
            z: z(0.0),
            angle: -(z(0.5) - z(-0.5)).atan2(x(0.5) - x(-0.5)),
            brightness: if index as usize == selected {
                brightness
            } else {
                0.4 + 0.6 * highlight(0.0)
            },
        };
        out.count += 1;
    }
    out
}

pub fn queued_cover(index: usize, count: usize) -> Cover {
    let pos = index as f32 / (count as f32).max(5.0);
    Cover {
        index,
        x: -0.35 + 0.06 * pos,
        y: 0.0,
        z: 0.3 - 0.2 * pos,
        angle: -0.0,
        brightness: 1.0,
    }
}

pub fn icons(chart: &Chart, mut x: f32, width: f32) -> Icons {
    let mut out = Icons::default();
    let mut push = |sprite, overlap| {
        out.entries[out.count] = Icon { sprite, x };
        out.count += 1;
        x -= if overlap { 0.3 * width } else { width };
    };
    if !chart.dance.tracks.is_empty() {
        push(6, false);
    }
    if chart.band.has("Drums") {
        push(4, false);
    }
    let bass = chart.band.has("Bass");
    let guitars = ["Guitar", "Coop guitar", "Rhythm guitar"]
        .into_iter()
        .filter(|name| chart.band.has(name))
        .count()
        + usize::from(bass);
    for i in (0..guitars).rev() {
        push(if i == 0 && bass { 3 } else { 2 }, i > 0);
    }
    // A generated combined duet track does not get a third microphone.
    for i in (0..chart.vocals.tracks.len().min(2)).rev() {
        push(1, i > 0);
    }
    out
}

pub fn jukebox_title(position: f64, length: f64, has_background: bool) -> bool {
    let remaining = length - position;
    let distance = if position < remaining {
        position
    } else {
        remaining
    };
    !has_background || distance < 3.0
}

#[test]
fn cover_smoothstep_clamps_both_ascending_and_descending_edges() {
    for (begin, end) in [(0., 1.), (-1., 1.), (3.5, 0.)] {
        let span = end - begin;
        assert_eq!(smoothstep(begin, end, begin - span), 0.);
        assert_eq!(smoothstep(begin, end, begin), 0.);
        assert_eq!(smoothstep(begin, end, begin + 0.5 * span), 0.5);
        assert_eq!(smoothstep(begin, end, end), 1.);
        assert_eq!(smoothstep(begin, end, end + span), 1.);
    }
}
