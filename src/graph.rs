//! Karaoke graph. Preserve single precision coordinates and texture interpolation
//! while using double precision song time, just as in the original renderer.
mod color;
pub use color::{Color, color};
mod draw;
mod layers;
mod media;
pub use media::Media;
pub use skins::Image;
mod meter;
pub(crate) use meter::{score_progress, song_progress};
pub(crate) use skins::{
    FeedbackLabels, IntroTheme, audio_devices_theme, counters, instrument_menu_theme, intro_theme,
    load_label, playlist_screen_theme, popup_text, result_text, sing_theme, songs_theme,
};
pub(crate) type AssetResult<T> = Result<T, Box<dyn std::error::Error>>;

mod fontconfig;
mod glyphs;
mod lyrics;
mod skins;
mod wrap;
pub(crate) use glyphs::menu_labels;
pub use glyphs::{MenuLabels, Text, text};
mod run;
mod staff;
mod voice;
pub use staff::{Graph, graph};
pub(crate) use voice::VocalArt;

mod raster;
mod text;
pub use text::{cells, font, tab_stops};
mod theme;
use crate::animation::remainder;
use crate::vocals::{frequency_to_note, pitch_difference};
pub use lyrics::{Lyrics, layout, lyrics, score_layout};
use std::f64::consts::TAU;

pub(crate) use theme::load_fonts;
pub use theme::{text_layout, text_theme};

/// Each SDL context owns one set of matrix stacks and shader bindings.
/// Window borrows end before dispatching a nested loading screen.
pub struct DrawState {
    pub(crate) layers: crate::display::Transforms,
    pub(crate) binding: crate::shader::Binding,
}

pub type DrawGuard<'a> = std::cell::RefMut<'a, DrawState>;

impl Default for DrawState {
    fn default() -> Self {
        Self {
            layers: crate::display::transforms(),
            binding: Default::default(),
        }
    }
}

mod model;
mod painter;
pub mod types {
    pub use super::{
        DrawState,
        model::*,
        painter::{Painter, SpriteDraw},
    };
    pub(crate) use crate::assets::Backgrounds;
    pub(crate) use crate::charts::types::VocalLine;
    pub(crate) use crate::display::types::LyricColors;
    pub(crate) use crate::library::types::Chart;
    pub(crate) use crate::textures::types::Raster;
    pub(crate) use crate::textures::types::Vertex;
    pub(crate) use crate::textures::{
        Texture,
        types::{Layout, Quad},
    };
}

use crate::charts::types::SungNote;
use crate::textures::types::Vertex;
use types::{Bar, Pitch, Range, Star, View, WaveMesh};

const PIXELS: f32 = 0.2;
const STEP: f64 = 0.01;

pub(crate) fn fixed(mode: u32, span: f32) -> bool {
    match mode {
        1 => true,
        2..=5 => span <= (mode * 6) as f32,
        _ => false,
    }
}

pub fn scale(notes: &[SungNote], low: f32, high: f32, time: f64, dynamic: bool) -> Range {
    let mut result = Range {
        min1: high,
        min2: high,
        max1: low,
        max2: low,
    };
    for n in notes {
        if dynamic && (n.begin >= time + 15.0 || time.is_nan() || n.begin.is_nan()) {
            break;
        }
        if n.kind == b'-' {
            continue;
        }
        result.min1 = result.min1.min(n.pitch);
        result.max1 = result.max1.max(n.pitch);
        if !dynamic || n.begin <= time + 8.0 {
            result.min2 = result.min2.min(n.pitch);
            result.max2 = result.max2.max(n.pitch);
        }
    }
    result
}

pub fn project(time: f64, top: f64, bottom: f64, height: f32, x: f32, y: f32) -> View {
    let max = (top + 7.0) as f32;
    let min = (bottom - 7.0) as f32;
    let unit = -height / (48.0 * height).max(max - min);
    View {
        time,
        unit,
        base_x: (f64::from(-PIXELS) - time * f64::from(PIXELS) + f64::from(x)) as f32,
        base_y: -0.5 * (min + max) * unit + y,
        min,
        max,
    }
}

impl types::Staff {
    pub fn scroll(&mut self, notes: &[SungNote], time: f64) {
        // Compute the cutoffs in the original single precision before
        // applying them to the double precision song clock.
        let left = time - f64::from((-PIXELS + 0.5) / PIXELS);
        let right = time - f64::from((-PIXELS - 0.5) / PIXELS);
        let elapsed = self.time.replace(time).map_or(1., |last| time - last);
        if elapsed < 0. || self.first > notes.len() {
            self.first = 0;
        }
        while self.first < notes.len() {
            let note = notes[self.first];
            if note.kind == b'-' || note.end < left {
                self.first += 1;
            } else {
                break;
            }
        }
        let visible = notes
            .get(self.first)
            .is_some_and(|note| note.begin <= time + 3.);
        // At 60 Hz the staff used to fade by 0.02 per frame. Snap on rewind.
        let target = f64::from(visible);
        self.alpha = if elapsed < 0. {
            target
        } else {
            crate::animation::advance(self.alpha.into(), target, 1.2, elapsed)
        } as f32;
        self.end = self.first;
        if self.alpha > 0.0 {
            while self.end < notes.len() && notes[self.end].begin < right {
                self.end += 1;
            }
        }
    }
}

pub fn placement(position: types::SingerPosition) -> types::Placement {
    use types::SingerPosition as P;
    let (x, y, width, height, small_stars) = match position {
        P::Top => (0.0, -0.16, 1.0, 0.32, true),
        P::Bottom => (0.0, 0.16, 1.0, 0.32, true),
        P::Left => (-0.25, 0.0, 0.5, 0.5, false),
        P::Right => (0.25, 0.0, 0.5, 0.5, false),
        _ => (0.0, 0.0, 1.0, 0.5, false),
    };
    types::Placement {
        x,
        y,
        width,
        height,
        small_stars,
    }
}

#[derive(Clone, Copy, Default)]
struct WaveCursor {
    first: usize,
    time: f64,
}

impl WaveCursor {
    fn start(&mut self, notes: &[SungNote], time: f64) -> usize {
        // The pitch trace starts earlier than the note bars. Remember
        // only its left edge, never the end of the last rendered wave.
        if time < self.time || self.first > notes.len() {
            self.first = 0;
        }
        self.time = time;
        while notes
            .get(self.first)
            .is_some_and(|n| n.kind == b'-' || time > n.end)
        {
            self.first += 1;
        }
        self.first
    }
}

impl View {
    pub fn freestyle(&self, n: &SungNote, aspect: f32) -> types::Freestyle {
        types::Freestyle {
            x: (f64::from(self.base_x) + 0.5 * (n.begin + n.end) * f64::from(PIXELS)) as f32,
            y: self.base_y + n.pitch * self.unit,
            width: (n.end - n.begin) as f32 * PIXELS,
            height: -self.unit * 12.0,
            offset: (0.1 * self.time / f64::from(aspect)) as f32,
        }
    }

    fn left(&self, n: &SungNote) -> f32 {
        (f64::from(self.base_x) + n.begin * f64::from(PIXELS) + f64::from(self.unit)) as f32
    }

    pub fn star(&self, n: &SungNote, offset: f32, small: bool) -> Star {
        let w = ((n.end - n.begin) * f64::from(PIXELS) - f64::from(self.unit * 2.0)) as f32;
        let rotation = remainder(self.time * 5.0, TAU) as f32;
        Star {
            x: self.left(n) + w - (offset + 1.2) * -self.unit,
            y: self.base_y + (n.pitch + 0.4) * self.unit,
            rotation,
            zoom: (((rotation - 180.0) / 360.0).abs() * 0.8 + 0.6)
                * (if small { 2.3 } else { 2.0 })
                * -self.unit,
        }
    }

    pub fn bar(&self, n: &SungNote, height: f32) -> Bar {
        let x = self.left(n);
        let y0 = self.base_y + (n.previous + height) * self.unit;
        let y1 = self.base_y + (n.pitch + height) * self.unit;
        let cap = -self.unit * 2.0;
        let w = (n.end - n.begin) as f32 * PIXELS + cap;
        let h = cap * height;
        let mut vertices = [Vertex::default(); 8];
        let mut column = |i: usize, x: f32, y: f32, u: f32| {
            vertices[2 * i] = Vertex::flat(x, y, u, 0.);
            vertices[2 * i + 1] = Vertex::flat(x, y + h, u, 1.);
        };
        column(0, x, y0, 0.0);
        if w >= 2.0 * cap {
            let t = cap / w;
            column(1, x + cap, (1.0 - t) * y0 + t * y1, 0.5);
            column(2, x + w - cap, t * y0 + (1.0 - t) * y1, 0.5);
        } else {
            // Short notes crop the two caps, preserving their aspect ratio.
            let mid = 0.5 * (y0 + y1);
            let crop = 0.25 * w / cap;
            column(1, x + 0.5 * w, mid, crop);
            column(2, x + 0.5 * w, mid, 1.0 - crop);
        }
        column(3, x + w, y1, 1.0);
        Bar { vertices }
    }

    pub fn wave(
        &self,
        notes: &[SungNote],
        pitch: &[Pitch],
        tuning: f64,
        width: f32,
        color: crate::vocals::types::StarColor,
        mesh: &mut WaveMesh,
    ) {
        mesh.vertices.clear();
        mesh.strips.clear();
        self.append_wave(
            (notes, &mut WaveCursor::default()),
            pitch,
            tuning,
            width,
            color,
            mesh,
        );
    }

    fn append_wave(
        &self,
        (notes, cursor): (&[SungNote], &mut WaveCursor),
        pitch: &[Pitch],
        tuning: f64,
        width: f32,
        color: crate::vocals::types::StarColor,
        mesh: &mut WaveMesh,
    ) {
        let mut strip = mesh.vertices.len();
        let vertex = |x, y, u, v| Vertex {
            color: [color.r, color.g, color.b, 1.],
            ..Vertex::flat(x, y, u, v)
        };
        if notes.is_empty() {
            return;
        }
        let first = ((self.time - 0.5 / f64::from(PIXELS)).max(0.0) / STEP) as usize;
        if first >= pitch.len() {
            return;
        }
        // Texture phase is accumulated from the last break, even offscreen.
        let mut start = first;
        while start > 0 && !pitch[start].frequency.is_nan() {
            start -= 1;
        }
        let offset = (2.0 * self.time) as f32;
        let mut u = offset;
        let mut time = start as f64 * STEP;
        // Advance the clock by the same individual steps as on screen.
        // Multiplication would change exact note-boundary comparisons.
        for s in &pitch[start..first] {
            time += STEP;
            if !s.frequency.is_nan() {
                u += (s.frequency * 0.001) as f32;
            }
        }
        let mut last = f64::NAN;
        let mut next = cursor.start(notes, time);
        for s in &pitch[first..] {
            let t = time;
            time += STEP;
            if s.frequency.is_nan() {
                last = f64::NAN;
                u = offset;
                continue;
            }
            u += (s.frequency * 0.001) as f32;
            let x = (f64::from(-PIXELS) + (t - self.time) * f64::from(PIXELS)) as f32;
            while notes.get(next).is_some_and(|n| n.kind == b'-' || t > n.end) {
                next += 1;
            }
            // After the last note the old renderer dereferenced the end iterator.
            let mut prev = next.min(notes.len() - 1);
            while prev > 0 && (notes[prev].kind == b'-' || t < notes[prev].begin) {
                prev -= 1;
            }
            let previous = &notes[prev];
            let target = match notes.get(next) {
                Some(n) if previous.kind != b'-' && t >= previous.begin => {
                    0.5 * f64::from(n.pitch + previous.pitch)
                }
                Some(n) => f64::from(n.pitch),
                None => f64::from(previous.pitch),
            };
            let value = target + pitch_difference(target, frequency_to_note(s.frequency, tuning));
            let y = (f64::from(self.base_y) + value * f64::from(self.unit)) as f32;
            if last.is_nan() || (last - value).abs() > 1.0 {
                mesh.finish_strip(strip);
                strip = mesh.vertices.len();
                mesh.vertices.push(vertex(x, y, u, 0.5));
            } else {
                let mut h = (1.0 + s.db / 60.0).clamp(0.0, 1.0) + 0.5;
                h *=
                    f64::from(width) * (1.0 + 0.2 * (f64::from(u) - 2.0 * f64::from(offset)).sin());
                h *= f64::from(-self.unit);
                mesh.vertices.push(vertex(x, y - h as f32, u, 0.));
                mesh.vertices.push(vertex(x, y + h as f32, u, 1.));
            }
            last = value;
        }
        mesh.finish_strip(strip);
    }
}

impl WaveMesh {
    fn finish_strip(&mut self, first: usize) {
        let count = self.vertices.len() - first;
        if count > 3 {
            self.strips.push(types::Strip { first, count });
        }
    }
}
