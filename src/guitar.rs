//! Guitar, bass and drums. Chords own their timing data. Holds reference hit
//! events by index, so neither event growth nor a chart change can dangle them.
mod band;
mod effects;
mod neck;
use crate::animation::advance;
pub use band::cached_band;
pub(crate) use effects::append_tail_strip;
pub use effects::{Effects, bar};
pub(crate) use effects::{fret_color, fret_x, tail_strip};
pub(crate) use neck::fret_alpha;
pub(crate) use neck::shake;
pub use neck::{Fret, TailRow, fill_strip, fret_y, head, neck_beats, tail};

pub mod types {
    pub use crate::library::types::Band;

    #[derive(Clone, Copy, Default)]
    pub struct Span {
        pub begin: f64,
        pub end: f64,
    }
    #[derive(Clone, Default)]
    pub struct Part {
        pub name: String,
        pub frets: Vec<Lane>,
    }
    #[derive(Clone)]
    pub struct Lane {
        pub pitch: u32,
        pub notes: Vec<Span>,
    }

    #[derive(Clone, Copy, Default)]
    pub struct Settings {
        pub miss_penalty: bool,
        pub miss_volume_percent: [u32; 5],
    }

    pub(crate) use crate::textures::types::Vertex;
    #[derive(Default)]
    pub struct Chord {
        pub begin: f64,
        pub end: f64,
        pub ends: [f64; 5],
        pub releases: [f64; 5],
        pub fret: [bool; 5],
        pub cymbal: [bool; 5],
        pub event: [usize; 5],
        pub polyphony: u32,
        pub status: u32,
        pub tappable: bool,
        pub passed: bool,
        pub score: f32,
    }
    #[derive(Default)]
    pub struct State {
        pub score: f64,
        pub factor: f64,
        pub meter: f64,
        pub streak: i32,
        pub longest: i32,
        pub solo: bool,
        pub whammy: f64,
        pub fill_hits: f32,
        pub level: u32,
    }
    #[derive(Default)]
    pub struct RenderedFret {
        pub fret: u32,
        pub begin: f64,
        pub color: Tint,
        pub head: Head,
        pub glow: bool,
        pub whammy: f32,
        pub kick: bool,
        pub cap: f32,
        pub cap_scale: f32,
    }

    #[derive(Default)]
    pub struct DrumFill {
        pub visible: bool,
        pub begin: f64,
        pub end: f64,
    }

    pub struct NeckBeat {
        pub time: f64,
        pub y: f32,
        pub texture: f32,
        pub alpha: f32,
    }

    #[derive(Default)]
    pub struct Head {
        pub y: f32,
        pub cap: f32,
        pub end: f32,
        pub alpha: f32,
        pub scale: f32,
        pub sustain: bool,
    }

    #[derive(Debug, Default, Copy, Clone, PartialEq)]
    pub struct Tint {
        pub channels: [f32; 4],
    }
}

use types::{Chord, Lane, Settings, Span, State};

/// A pick miss has no associated fret. Select its sample only when
/// playing the effect, after applying the local animation updates.
#[derive(Debug, Clone, Copy)]
pub enum Effect {
    Miss(Option<u32>),
    Flame(u32),
    Kick,
    ErrorMeter(f32),
    Power,
    SoloEnded(u32),
    Streak(u32),
    Passed(f64),
}

const WINDOW: f64 = 0.15;
const PAST: f32 = -0.2;
const FUTURE: f32 = 1.5;
const KIDS: u32 = 0;
const PICK_UP: u32 = 10;
const PICK_DOWN: u32 = 11;
const GODMODE: u32 = 0xf00;
const WHAMMY: u32 = 0xf01;

pub(crate) fn base_pitch(level: u32) -> u32 {
    [60, 60, 72, 84, 96]
        .get(level as usize)
        .copied()
        .unwrap_or(0)
}

fn points(error: f64) -> f32 {
    if error < 0.03 {
        50.0
    } else if error < 0.05 {
        45.0
    } else if error < 0.1 {
        30.0
    } else if error < WINDOW {
        15.0
    } else {
        0.0
    }
}

impl Span {
    fn length(self) -> f64 {
        self.end - self.begin
    }
    fn in_window(self, t: f64) -> bool {
        t >= self.begin - WINDOW && t <= self.end + WINDOW
    }
}

impl Chord {
    fn missed(&self, drums: bool) -> bool {
        if drums {
            self.status < self.polyphony
        } else {
            self.status == 0
        }
    }

    fn matches(&self, frets: &[bool; 5]) -> bool {
        if self.polyphony != 1 {
            return self.fret == *frets;
        }
        // Single notes allow lower frets to be held down.
        self.fret.iter().rposition(|&x| x) == frets.iter().rposition(|&x| x)
    }
}

struct Hit {
    chord: usize,
    end: f64,
    held_until: f64,
    glow_until: f64,
    whammy: f64,
}

#[derive(Default)]
struct Chart {
    chords: Vec<Chord>,
    solos: Vec<Span>,
    fills: Vec<Span>,
    maximum: f64,
}

impl Chart {
    fn build(lanes: &[Lane], level: u32, mode: Mode) -> Self {
        let find = |pitch| {
            lanes
                .iter()
                .find(|l| l.pitch == pitch)
                .map(|l| l.notes.as_slice())
                .unwrap_or_default()
        };
        let base = base_pitch(level);
        let mut pending: [&[Span]; 5] = std::array::from_fn(|i| find(base + i as u32));
        let mut chart = Self::default();
        while let Some(time) = pending
            .iter()
            .filter_map(|s| s.first().map(|n| n.begin))
            .min_by(f64::total_cmp)
        {
            let mut chord = Chord {
                begin: time,
                ..Default::default()
            };
            for (fret, notes) in pending.iter_mut().enumerate() {
                let Some((note, tail)) = notes.split_first() else {
                    continue;
                };
                if note.begin > time {
                    continue;
                }
                chord.end = chord.end.max(note.end);
                chord.ends[fret] = note.end;
                chord.fret[fret] = true;
                chord.polyphony += 1;
                chart.maximum += 50.0;
                if !mode.drums && note.length() > 0.0 {
                    chart.maximum += 50.0 * note.length();
                }
                *notes = tail;
            }
            if !mode.drums
                && chord.polyphony == 1
                && let Some(prev) = chart.chords.last()
            {
                chord.tappable = prev.end + WINDOW >= time
                    && !prev.fret.iter().zip(chord.fret).any(|(&a, b)| a && b);
            }
            chart.chords.push(chord);
        }

        if mode.drums {
            for fret in 2..5 {
                let mut toms = find(108 + fret as u32).iter().peekable();
                for chord in chart.chords.iter_mut().filter(|c| c.fret[fret]) {
                    while toms.next_if(|tom| tom.end <= chord.begin).is_some() {}
                    chord.cymbal[fret] = toms.peek().is_none_or(|tom| chord.begin < tom.begin);
                }
            }
        }
        chart
            .solos
            .extend(find(103).iter().copied().filter(|s| s.length() >= 6.0));
        chart.fills.extend_from_slice(find(124));
        if (!mode.drums || mode.big_rock_ending)
            && let Some(last) = chart.fills.last()
        {
            chart.maximum += 50.0 * last.length();
        }
        chart
    }
}

/// Instrument and chart rules that stay fixed for a performance.
#[derive(Clone, Copy, Default)]
pub struct Mode {
    pub drums: bool,
    /// Distinguish cymbals from toms on a drum kit.
    pub pro: bool,
    /// The last drum fill awards ending points instead of activating power.
    pub big_rock_ending: bool,
}

pub struct Guitar {
    mode: Mode,
    chart: Chart,
    next: usize,
    first_visible: usize,
    fill: Option<usize>,
    fill_score: f32,
    next_solo: usize,
    milestone: i32,
    state: State,
    hits: Vec<Hit>,
    holds: [Option<usize>; 5],
    pressed: [bool; 10],
    frame_time: Option<f64>,
    correctness: f64,
    correctness_target: f64,
    power: f64,
    effects: Vec<Effect>,
}

impl Guitar {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            chart: Chart::default(),
            next: 0,
            first_visible: 0,
            fill: None,
            fill_score: 0.0,
            next_solo: 0,
            milestone: 0,
            state: State::default(),
            hits: Vec::new(),
            holds: [None; 5],
            pressed: [false; 10],
            frame_time: None,
            correctness: 1.0,
            correctness_target: 1.0,
            power: 0.0,
            effects: Vec::with_capacity(8),
        }
    }

    pub fn select(&mut self, lanes: &[Lane], level: u32) -> bool {
        let base = base_pitch(level);
        if base == 0 || !lanes.iter().any(|l| (base..base + 5).contains(&l.pitch)) {
            return false;
        }
        let mut chart = Chart::build(lanes, level, self.mode);
        let usable = chart.chords.len() > 1;
        if usable {
            self.state.level = level;
        } else {
            chart = Chart::build(lanes, self.state.level, self.mode);
        }
        self.state.factor = 10000.0 / chart.maximum;
        self.chart = chart;
        self.next = 0;
        self.first_visible = 0;
        self.next_solo = 0;
        self.holds.fill(None);
        self.fill = None;
        usable
    }

    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn chords(&self) -> &[Chord] {
        &self.chart.chords
    }
    pub(crate) fn fills(&self) -> &[Span] {
        &self.chart.fills
    }
    pub(crate) fn solos(&self) -> &[Span] {
        &self.chart.solos
    }
    fn fill_index(&self) -> usize {
        self.fill.unwrap_or(self.chart.fills.len())
    }
    pub(crate) fn fill_span(&self) -> Option<Span> {
        self.fill.map(|i| self.chart.fills[i])
    }
    fn is_power_fill(&self) -> bool {
        self.mode.drums
            && (!self.mode.big_rock_ending || self.fill_index() + 1 != self.fills().len())
    }

    pub(crate) fn pro_mode(&self) -> bool {
        self.mode.pro
    }

    pub(crate) fn notifications(&self) -> &[Effect] {
        &self.effects
    }

    pub(crate) fn drums(&self) -> bool {
        self.mode.drums
    }

    pub(crate) fn can_activate(&self) -> bool {
        self.state.meter > 6000.0
    }
    pub(crate) fn starpower(&self) -> f64 {
        self.power
    }
    pub(crate) fn correctness(&self) -> f64 {
        self.correctness
    }
    pub fn glow(&self, event: usize) -> f64 {
        self.hits.get(event.wrapping_sub(1)).map_or(0.0, |h| {
            advance(
                1.,
                0.,
                5.,
                self.frame_time.unwrap_or_default() - h.glow_until,
            )
        })
    }
    pub fn whammy(&self, event: usize) -> f64 {
        self.hits
            .get(event.wrapping_sub(1))
            .map_or(0.0, |h| h.whammy)
    }
    pub fn pressed(&self, button: u32) -> bool {
        self.pressed.get(button as usize).copied().unwrap_or(false)
    }
    pub(crate) fn set_pressed(&mut self, button: u32, down: bool) {
        if let Some(key) = self.pressed.get_mut(button as usize) {
            *key = down;
        }
    }

    fn end_streak(&mut self) {
        self.state.streak = 0;
        self.milestone = 0;
    }
    fn count_hit(&mut self) {
        self.state.streak += 1;
        self.state.longest = self.state.longest.max(self.state.streak);
    }
    pub(crate) fn reset_score(&mut self) {
        self.end_streak();
        self.state.longest = 0;
        self.state.score = 0.0;
        self.state.meter = 0.0;
    }
    fn activate(&mut self) {
        if self.can_activate() {
            self.state.meter = 0.0;
            self.power = 1.0;
            self.effects.push(Effect::Power);
        }
    }

    /// Only the song clock advances gameplay. A paused or unavailable clock
    /// leaves the score, power and sustain multipliers frozen.
    pub fn begin_frame(&mut self, time: f64) {
        if time.is_finite()
            && let Some(last) = self.frame_time.replace(time)
        {
            let elapsed = (time - last).max(0.);
            self.correctness = advance(self.correctness, self.correctness_target, 5., elapsed);
            self.power = (self.power - 0.1 * elapsed).max(0.);
        }
        self.state.whammy = 0.0;
        let fills = &self.chart.fills;
        let Some(last) = fills.len().checked_sub(1) else {
            return;
        };
        let horizon = time + f64::from(FUTURE);
        if let Some(i) = self.fill {
            if time > fills[i].end - f64::from(PAST) && (i != last || self.is_power_fill()) {
                self.clear_fill();
            }
        } else if self.mode.drums && self.can_activate() {
            self.fill = fills.iter().position(|f| f.begin >= horizon);
        } else if (!self.mode.drums && fills[last].begin >= horizon)
            || (self.mode.drums && self.mode.big_rock_ending && fills[last].begin <= horizon)
        {
            self.fill = Some(last);
        }
    }

    fn clear_fill(&mut self) {
        self.state.fill_hits = 0.0;
        self.fill_score = 0.0;
        self.fill = None;
    }

    fn finish_ending(&mut self) {
        if self.state.fill_hits > 0.0
            && self.next + 1 == self.chart.chords.len()
            && let Some(fill) = self.fill_span()
        {
            let length = fill.length() as f32;
            if self.state.fill_hits / length >= 6.0 {
                self.state.score += f64::from(self.fill_score);
                self.state.score += f64::from(50.0 * length);
            }
            self.clear_fill();
        }
    }

    // A menu or pause can consume a release. End the sustain without
    // running pull-off detection or scoring another chord.
    pub(crate) fn release_fret(&mut self, button: u32, time: f64, settings: Settings) {
        if !self.mode.drums && button < 5 {
            self.end_hold(button as usize, time, self.miss_volume(settings));
        }
    }

    fn end_hold(&mut self, fret: usize, time: f64, volume: f64) {
        let Some(i) = self.holds[fret].take() else {
            return;
        };
        self.advance_hold(i, time);
        let hit = &mut self.hits[i];
        hit.glow_until = self.frame_time.unwrap_or_default();
        hit.whammy = 0.;
        let chord = &mut self.chart.chords[hit.chord];
        if time > 0. && time > chord.begin + WINDOW && time < hit.end - WINDOW {
            chord.releases[fret] = time;
            self.correctness = volume;
        }
    }

    fn fail(&mut self, time: f64, fret: i32, penalty: bool, volume: f64) {
        if fret == -1 {
            for i in 0..5 {
                self.end_hold(i, time, volume);
            }
        }
        if self.starpower() < f64::from(0.01_f32) {
            self.effects.push(Effect::Miss(fret.try_into().ok()));
            if penalty {
                self.state.score -= if self.state.level == KIDS { 25.0 } else { 50.0 };
            }
            self.correctness = volume;
            self.correctness_target = volume;
        }
        self.end_streak();
    }

    fn record_hit(&mut self, fret: usize) {
        let chord = &mut self.chart.chords[self.next];
        if !chord.fret[fret] {
            return;
        } // Kids can hit an absent pad.
        if !self.mode.drums {
            self.holds[fret] = Some(self.hits.len());
        }
        self.hits.push(Hit {
            chord: self.next,
            end: chord.ends[fret],
            held_until: chord.begin,
            glow_until: self.frame_time.unwrap_or_default(),
            whammy: 0.,
        });
        chord.event[fret] = self.hits.len();
    }

    fn miss_volume(&self, settings: Settings) -> f64 {
        let volume = settings.miss_volume_percent[self.state.level as usize];
        f64::from(volume.min(100)) / 100.0
    }

    pub fn input(&mut self, time: f64, button: u32, value: f64, settings: Settings) -> &[Effect] {
        self.effects.clear();
        let down = value != 0.0;
        let penalty = settings.miss_penalty;
        let volume = self.miss_volume(settings);
        if self.mode.drums {
            if !down {
                return &self.effects;
            }
            let layer = button >> 8;
            let pad = (button & 255) as usize;
            if layer < 8 && pad < 5 {
                self.drum_hit(time, layer, pad, penalty, volume);
            }
        } else {
            if button == GODMODE && down {
                self.activate();
            }
            if button == WHAMMY {
                self.state.whammy = value.clamp(0.0, 1.0);
            }
            if button < 5 && !down {
                self.end_hold(button as usize, time, volume);
            }
            self.play(time, button, down, penalty, volume);
        }
        if self.state.score < 0.0 {
            self.state.score = 0.0;
        }
        &self.effects
    }

    fn closest(
        &self,
        time: f64,
        mut accepts: impl FnMut(usize, &Chord) -> bool,
    ) -> Option<(usize, f64)> {
        let mut tolerance = WINDOW;
        let mut best = None;
        for (i, chord) in self.chart.chords.iter().enumerate().skip(self.next) {
            if chord.begin > time + tolerance {
                break;
            }
            let error = chord.begin - time;
            if accepts(i, chord) && error.abs() < tolerance {
                tolerance = error.abs();
                best = Some((i, error));
            }
        }
        best
    }

    // A hit can move past chords whose timing windows are still open.
    // They will never reach the timeout check in update.
    fn advance_to_hit(&mut self, best: usize) {
        if self.chart.chords[self.next..best]
            .iter()
            .any(|c| c.missed(self.mode.drums))
        {
            self.end_streak();
        }
        self.next = best;
    }

    fn drum_hit(&mut self, time: f64, layer: u32, fret: usize, penalty: bool, volume: f64) {
        if let Some(fill) = self.fill_span().filter(|f| f.in_window(time)) {
            self.state.fill_hits += 1.0;
            if fret == 4 && time >= fill.end - WINDOW && self.is_power_fill() {
                if f64::from(self.state.fill_hits) >= 6.0 * fill.length() {
                    self.activate();
                    self.state.score += f64::from(self.fill_score);
                }
                self.fill_score = 0.0;
                self.state.fill_hits = 0.0;
            }
            self.effects.push(Effect::Flame(fret as u32));
            return;
        }
        let kids = self.state.level == KIDS;
        let Some((best, error)) = self.closest(time, |_, c| {
            let available = if kids {
                c.status != c.polyphony
            } else {
                c.fret[fret] && c.event[fret] == 0
            };
            available
                && (!self.mode.pro || fret <= 1 || layer == if c.cymbal[fret] { 2 } else { 1 })
        }) else {
            self.fail(time, fret as i32, penalty, volume);
            return;
        };
        self.advance_to_hit(best);
        let chord = &mut self.chart.chords[best];
        chord.status += 1;
        self.correctness = 1.;
        self.correctness_target = f64::from(chord.status) / f64::from(chord.polyphony);
        let score = points(if kids { error.abs() / 2.0 } else { error.abs() });
        chord.score += score;
        let complete = chord.status == chord.polyphony;
        self.record_hit(fret);
        self.state.score += f64::from(score);
        if !self.chart.fills.is_empty() {
            self.state.meter += f64::from(score);
        }
        self.effects.push(Effect::Flame(fret as u32));
        if fret == 0 {
            self.effects.push(Effect::Kick);
        }
        if complete {
            self.count_hit();
            self.finish_ending();
            self.effects.push(Effect::ErrorMeter(error as f32));
        }
    }

    fn play(&mut self, time: f64, button: u32, down: bool, penalty: bool, volume: f64) {
        let picked = matches!(button, PICK_UP | PICK_DOWN) && down;
        if self.fill_span().is_some_and(|f| f.in_window(time)) {
            if down && button < 5 {
                self.state.fill_hits += 1.0;
                self.effects.push(Effect::Flame(button));
            }
            return;
        }

        let mut frets = [false; 5];
        let inactive = || self.starpower() < f64::from(0.001_f32);
        if picked {
            frets.copy_from_slice(&self.pressed[1..6]);
        } else {
            if button >= 5 || (self.correctness() < 0.5 && inactive()) {
                return;
            }
            let fret = button as usize;
            if self.pressed[fret + 2..6].iter().any(|&held| held) {
                return;
            }
            if down {
                frets[fret] = true;
            } else if let Some(lower) = self.pressed[1..fret + 1].iter().rposition(|&held| held) {
                frets[lower] = true;
            } else {
                return;
            }
        }

        let Some((best, error)) = self.closest(time, |i, c| {
            if c.status > 1 {
                return false;
            }
            if !picked
                && (c.status > 0
                    || !c.tappable
                    || ((i == 0 || self.chart.chords[i - 1].status == 0) && inactive()))
            {
                return false;
            }
            c.matches(&frets)
        }) else {
            if picked {
                self.fail(time, -1, penalty, volume);
            }
            return;
        };
        self.advance_to_hit(best);
        let chord = &mut self.chart.chords[best];
        let first = chord.score == 0.0;
        self.state.score -= f64::from(chord.score);
        self.state.meter -= f64::from(chord.score);
        chord.score = points(error.abs()) * chord.polyphony as f32;
        chord.status = 1 + u32::from(picked);
        self.state.score += f64::from(chord.score);
        self.state.meter += f64::from(chord.score);
        let played = chord.fret;
        if first {
            self.count_hit();
        }
        self.correctness = 1.;
        self.correctness_target = 1.;
        self.effects.push(Effect::ErrorMeter(error as f32));
        for (fret, hit) in played.into_iter().enumerate() {
            if !hit {
                continue;
            }
            if first {
                if let Some(previous) = self.holds[fret] {
                    self.advance_hold(previous, time);
                }
                self.record_hit(fret);
                self.effects.push(Effect::Flame(fret as u32));
            } else if self.holds[fret].is_none() {
                // A pick can replace the timing of a hammer-on. Resume a
                // released sustain at the pick without crediting the gap.
                let i = self.chart.chords[best].event[fret] - 1;
                self.hits[i].held_until = self.hits[i].held_until.max(time);
                self.holds[fret] = Some(i);
            }
        }
        self.finish_ending();
    }

    // Settle each interval exactly once, including a release between frames.
    fn advance_hold(&mut self, i: usize, time: f64) {
        if !time.is_finite() {
            return;
        }
        let hit = &mut self.hits[i];
        hit.glow_until = time;
        let impulse = self.state.whammy;
        if impulse > 0. {
            hit.whammy += 0.5;
        }
        hit.whammy = advance(hit.whammy, impulse, 0.5, time - hit.held_until).min(1.);
        let last = hit.end.min(time);
        let elapsed = last - hit.held_until;
        if elapsed <= 0. {
            return;
        }
        self.state.score += elapsed * 50. * self.correctness;
        let multiplier = if hit.whammy > f64::from(0.01_f32) {
            2.
        } else {
            1.
        };
        self.state.meter += f64::from((elapsed * 50. * multiplier) as f32);
        hit.held_until = last;
    }

    fn update_holds(&mut self, time: f64, volume: f64) {
        let mut count = 0;
        for (fret, index) in self.holds.into_iter().enumerate() {
            let Some(i) = index else { continue };
            // An early hit counts as held before it earns sustain points.
            count += 1;
            if time >= self.hits[i].end {
                self.end_hold(fret, time, volume);
            } else {
                self.advance_hold(i, time);
            }
        }
        if count > 0
            && let Some(chord) = self.chart.chords.get(self.next)
        {
            self.correctness_target =
                (f64::from(count) / f64::from(chord.polyphony)).clamp(0.0, 1.0);
        }
    }

    fn finish_solos(&mut self, time: f64) {
        // Wait for the last possible hit, then count the charted chords once.
        // Fast hits can move the input cursor before a chord times out.
        while let Some(solo) = self.chart.solos.get(self.next_solo)
            && time > solo.end + WINDOW
        {
            self.next_solo += 1;
            let chords = &self.chart.chords;
            let first = chords.partition_point(|c| c.begin < solo.begin);
            let mut score = 0.;
            let mut total = 0.;
            for chord in chords[first..].iter().take_while(|c| c.begin <= solo.end) {
                score += chord.score;
                total += chord.polyphony as f32 * 50.;
            }
            if total > 0. {
                self.effects
                    .push(Effect::SoloEnded((score / total * 100.) as u32));
            }
        }
    }

    pub fn update(&mut self, time: f64, settings: Settings) -> &[Effect] {
        self.effects.clear();
        let volume = self.miss_volume(settings);
        while let Some(c) = self.chart.chords.get(self.next) {
            if time.is_nan() || c.begin + WINDOW >= time {
                break;
            }
            let missed = c.missed(self.mode.drums);
            if missed {
                self.end_streak();
            }
            self.effects.push(Effect::Passed(time));
            self.next += 1;
        }
        if self
            .chart
            .chords
            .get(self.next)
            .is_some_and(|c| c.begin < time && c.status == 0)
        {
            self.correctness_target = volume;
        }
        if !self.mode.drums && time.is_finite() {
            self.update_holds(time, volume);
        }
        self.finish_solos(time);
        self.state.solo = self
            .chart
            .solos
            .iter()
            .any(|s| time >= s.begin && time <= s.end);
        if self.state.streak >= self.milestone + 50 {
            self.milestone += 50;
            self.state.meter += 500.0;
            self.effects.push(Effect::Streak(self.milestone as u32));
        }
        if self.starpower() > 0.01 {
            self.correctness = 1.;
            self.correctness_target = 1.;
        }
        if !time.is_nan() {
            self.lookahead(time);
        }
        &self.effects
    }

    fn lookahead(&mut self, time: f64) {
        let fill = self
            .fill_span()
            .filter(|f| f.begin - time <= f64::from(FUTURE));
        // Passed chords stay hidden even after a seek. Skip the contiguous
        // prefix only, since a sustain may outlast several following chords.
        for chord in &mut self.chart.chords[self.first_visible..] {
            let begin = (chord.begin - time) as f32;
            if begin > FUTURE {
                break;
            }
            let end = if self.mode.drums {
                begin
            } else {
                (chord.end - time) as f32
            };
            if end < PAST {
                chord.passed = true;
            } else if !chord.passed
                && chord.status == 0
                && fill.is_some_and(|f| f.in_window(chord.begin))
            {
                chord.status = chord.polyphony;
                self.fill_score += chord.polyphony as f32 * 50.0;
            }
        }
        while self
            .chart
            .chords
            .get(self.first_visible)
            .is_some_and(|c| c.passed)
        {
            self.first_visible += 1;
        }
    }
}
