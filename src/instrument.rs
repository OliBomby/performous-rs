//! Shared participation, countdown and menu presentation for dance and band players.
mod art;
pub use art::Artwork;
pub(crate) use art::controls;
mod band;
pub use band::{BandSession, Neck, band_session, neck};
mod controls;
pub(crate) use controls::InputClock;
mod overlay;
mod panel;
pub use overlay::{Overlay, overlay};
pub use panel::panel;
mod tracks;
pub use crate::game::miss_sample;
use crate::input::types::DevType;
pub use tracks::{Tracks, level_name, tracks};
use types::{Menu, Participation, Popup};

mod player;
pub(crate) use player::Player;

/// Keep the final beat outside the screen so the crossing triangles
/// still interpolate from their original endpoints. Stop at the first
/// visible row even if a chart contains later out-of-order beats.
pub(crate) fn first_beat(beats: &[f64], before: f64) -> usize {
    beats
        .iter()
        .take_while(|&&beat| beat < before)
        .count()
        .saturating_sub(1)
}

/// Repeated quarter and half turns are exact until the f32 mantissa fills up.
pub(crate) fn beat_texture(first: usize, step: f32) -> f32 {
    0.0 + first.min(1 << 24) as f32 * step
}

/// Player state and drawing parameters shared across the instrument views.
pub mod types {
    pub use super::Artwork;
    pub(crate) use crate::{
        graph::types::{DrawState, Painter, Texture},
        guitar::types::{Band, Tint},
        input::types::{Claim, DevType, NavButton, SourceType},
        menu::types::{Caption, State},
        playback::Output,
        textures::types::Vertex,
    };
    pub struct Controls {
        pub player: Participation,
        pub art: Box<Artwork>,
    }
    pub struct BandInfo {
        pub time: f64,
        pub menu: bool,
    }
    #[derive(Debug)]
    pub struct Participation {
        pub join_time: f64,
        pub passed: u32,
        pub countdown: i32,
        pub ready: bool,
    }

    #[derive(Debug)]
    pub struct Popup {
        pub alpha: f32,
        pub depth: f32,
        pub y: f32,
        pub reverse: bool,
    }
    #[derive(Debug)]
    pub struct Menu {
        pub scale: f32,
        pub height: f32,
        pub step: f32,
        pub margin: f32,
        pub text: f32,
        pub left: f32,
        pub right: f32,
        pub vertical: f32,
        pub hint_left: f32,
        pub hint_right: f32,
        pub left_key: u8,
        pub right_key: u8,
        pub up_down: bool,
        pub drum_keys: bool,
        pub y: f32,
    }
    #[derive(Debug, Clone, Copy)]
    pub struct Control {
        pub device: DevType,
        pub keyboard: bool,
        pub lefty: bool,
        pub menu: bool,
        pub source: SourceType,
        pub nav: NavButton,
        pub button: u32,
        pub value: f64,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Action {
        Idle,
        Open,
        Close,
        Previous,
        Next,
        Decrease,
        Increase,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Dispatch {
        Play,
        Skip,
        Reopen,
        Adjust,
    }
    #[derive(Debug)]
    pub struct Route {
        pub button: u32,
        pub panel: u32,
        pub hold: bool,
        pub flash: bool,
        pub action: Action,
        pub fret_action: i32,
        pub dispatch: Dispatch,
    }
    #[derive(Debug)]
    pub struct Track {
        pub name: String,
        pub levels: Vec<i32>,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Search {
        Initial,
        Keep,
        Step,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Choice {
        Keep,
        Track,
        Level,
        Rejoin,
    }
    #[derive(Debug)]
    pub struct Change {
        pub choice: Choice,
        pub level: i32,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Item {
        Close,
        Track,
        Difficulty,
        Lefty,
        Rejoin,
        Report,
        Restart,
        Quit,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum MarkKind {
        Up,
        Down,
        Left,
        Right,
        LeftKey,
        RightKey,
    }
    #[derive(Debug)]
    pub struct Mark {
        pub kind: MarkKind,
        pub x: f32,
        pub y: f32,
        pub key: u8,
    }
    #[derive(Debug)]
    pub struct PanelRow {
        pub selected: bool,
        pub alpha: f32,
        pub y: f32,
        pub caption: Caption,
        pub item: Item,
        pub enabled: bool,
    }
    #[derive(Debug, Default)]
    pub struct JoinLabels {
        pub ready: Caption,
        pub track: Caption,
        pub level: Caption,
        pub lefty: Caption,
        pub quit: Caption,
    }
    #[derive(Debug, Default)]
    pub struct PauseLabels {
        pub resume: Caption,
        pub report: Caption,
        pub rejoin: Caption,
        pub restart: Caption,
        pub quit: Caption,
    }
    #[derive(Debug)]
    pub struct Panel {
        pub nav: State,
        pub rows: Vec<PanelRow>,
        pub marks: Vec<Mark>,
        pub width: f32,
        pub track: u16,
        pub difficulty: u16,
        pub lefty: bool,
        pub rejoin: bool,
    }
    #[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
    pub enum PanelEffect {
        #[default]
        Idle,
        Changed,
        Report,
        Restart,
        Quit,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum BatchEnd {
        Drained,
        Adjust,
        Reopen,
    }
    #[derive(Debug, Default)]
    pub struct Response {
        pub effect: PanelEffect,
        pub name: String,
    }
    pub struct EventBatch {
        pub end: BatchEnd,
        pub responses: [Response; 2],
    }
    #[derive(Default)]
    pub struct Counter {
        pub text: Vec<u8>,
        pub x: f32,
        pub bottom: f32,
        pub height: f32,
        pub color: Tint,
    }
    pub struct Hint<'a> {
        pub label: &'a str,
        pub x: f32,
        pub alpha: f32,
    }

    pub struct NeckScene<'a> {
        pub painter: &'a Painter,
        pub output: &'a Output,
        pub beats: &'a [f64],
        pub time: f64,
        pub joining: bool,
        pub menu: bool,
        pub lefty: bool,
    }
}

pub fn participate(time: f64) -> Participation {
    Participation {
        join_time: if time < 0.0 { -1.0 } else { time + 3.0 },
        passed: 0,
        countdown: 3,
        ready: false,
    }
}

impl Participation {
    pub fn dead(&self) -> bool {
        self.join_time.is_nan() || self.passed >= 20
    }
    pub fn joining(&self, time: f64) -> bool {
        time < self.join_time
    }
    pub fn note_passed(&mut self, time: f64) {
        if !self.joining(time) {
            self.passed = self.passed.saturating_add(1);
        }
    }
    pub fn active(&mut self) {
        self.passed = 0;
    }
    pub fn show_pause_menu(&mut self, open: bool) -> bool {
        if self.ready || open {
            return false;
        }
        self.ready = true;
        true
    }
    pub fn count(&mut self, time: f64, first_note: f64) -> &'static str {
        let start = if time < first_note {
            first_note
        } else {
            self.join_time + 1.0
        };
        if !self.dead() && time < start && time >= start - f64::from(self.countdown) - 1.0 {
            let text = match self.countdown {
                3 => "- 3 -",
                2 => "- 2 -",
                1 => "- 1 -",
                _ => "Rock On!",
            };
            self.countdown -= 1;
            return text;
        }
        ""
    }
}

pub fn displayed_score(raw: f64, factor: f64) -> u32 {
    let points = raw * factor;
    // Allow a millionth of a point for accumulated floating-point error
    // at the perfect score. Keep truncation for all other scores.
    if points >= 10_000. - 1e-6 {
        10_000
    } else {
        points as u32
    }
}

pub fn popup(animation: f64) -> Popup {
    Popup {
        alpha: (1.0 - animation) as f32,
        depth: (0.5 * animation) as f32,
        y: (f64::from(0.1f32) - f64::from(0.03f32) * animation) as f32,
        reverse: animation > 0.999,
    }
}

pub fn menu(
    device: DevType,
    keyboard: bool,
    lefty: bool,
    width: f32,
    available: f64,
    text_height: f32,
    count: usize,
) -> Menu {
    let hints = keyboard && device != DevType::DancePad;
    let drums = device == DevType::Drums;
    let guitar = device == DevType::Guitar;
    let (left_key, right_key) = match (hints, guitar, lefty) {
        (false, _, _) => (0, 0),
        (true, true, true) => (b'Z', b'X'),
        (true, true, false) => (b'1', b'2'),
        _ => (b'U', b'P'),
    };
    let margin = if hints { 0.1 } else { 0.05 };
    let step = text_height * 0.7;
    let height = count as f32 * step + step;
    let x = -width * 0.5 + step + margin;
    let end = width * 0.5 - step - margin;
    let left = x - margin;
    let right = end + margin;
    Menu {
        // The first draw measures the text before we have a menu width.
        scale: if width > 0.0 {
            (available.min(0.5) / f64::from(width)) as f32
        } else {
            0.0
        },
        height,
        step,
        margin,
        text: x,
        left: if drums { right } else { left },
        right: if drums { left } else { right },
        vertical: left,
        hint_left: x - margin * 0.75,
        hint_right: end + margin * 0.25,
        left_key,
        right_key,
        up_down: !guitar,
        drum_keys: hints && drums,
        y: -height * 0.5 + step,
    }
}

impl Menu {
    fn measured_width(&self, text_width: f32) -> f32 {
        text_width + 2.0 * self.step + self.margin * 2.0
    }
}
