//! Rust layout state and geometry shared by the graph and screen renderers.
use super::{MenuLabels, Text};
use crate::graph::Image;
use crate::textures::types::{Gauge, Layout, Vertex};
use crate::vocals::types::StarColor;

#[derive(Debug, Default, Copy, Clone, PartialEq)]
pub struct Font {
    pub alignment: i32,
    pub weight: i32,
    pub style: i32,
    pub scale: f32,
    pub absolute_size: f32,
    pub border: f32,
    pub join: u8,
    pub cap: u8,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TextSize {
    pub width: f32,
    pub height: f32,
}

pub struct Ink {
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    pub inset: f32,
    pub border: f32,
    pub miter_limit: f32,
    pub join: u8,
    pub cap: u8,
    pub fill_enabled: bool,
    pub stroke_enabled: bool,
}

#[derive(Copy, Clone)]
pub struct Range {
    pub min1: f32,
    pub min2: f32,
    pub max1: f32,
    pub max2: f32,
}

#[derive(Debug, Default, Copy, Clone)]
pub struct TabStops {
    pub positions: [i32; 32],
    pub count: usize,
}

#[derive(Debug, Default, Copy, Clone)]
pub struct Cell {
    pub start: usize,
    pub len: usize,
    pub column: usize,
    pub width: f32,
}
#[derive(Debug, Default, Copy, Clone)]
pub struct TextPart {
    pub width: f32,
    pub height: f32,
    pub factor: f32,
    pub center: f32,
}
#[derive(Debug, Default)]
pub struct Glyph {
    pub end: usize,
    pub width: f32,
    pub height: f32,
    pub factor: f32,
}
#[derive(Default)]
pub struct TextRun {
    pub bytes: Vec<u8>,
    pub(super) original: Option<Vec<u8>>,
    pub glyphs: Vec<Glyph>,
    pub parts: Vec<TextPart>,
    pub lyrics: bool,
    pub(crate) retry_upload: bool,
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Align {
    AsIs,
    Left,
    Center,
    Right,
}

pub struct Origin {
    pub x: f32,
    pub y: f32,
    pub align: Align,
}

#[derive(Debug, Clone)]
pub struct TextTheme {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub font_size: f32,
    pub font_family: String,
    pub font_style: String,
    pub font_weight: String,
    pub anchor: String,
    pub stroke_width: f32,
    pub miter_limit: f32,
    pub join: String,
    pub cap: String,
    pub fill: [f32; 4],
    pub stroke: [f32; 4],
    pub unknown_colors: Vec<String>,
}
#[derive(Copy, Clone)]
pub struct Pitch {
    pub frequency: f64,
    pub db: f64,
}
#[derive(Debug, Default)]
pub struct Staff {
    pub time: Option<f64>,
    pub first: usize,
    pub end: usize,
    pub alpha: f32,
}
#[derive(Debug)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub small_stars: bool,
}
#[derive(Default)]
pub struct Freestyle {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub offset: f32,
}
#[derive(Default)]
pub struct View {
    pub time: f64,
    pub unit: f32,
    pub base_x: f32,
    pub base_y: f32,
    pub min: f32,
    pub max: f32,
}
pub struct Counters {
    pub score: Box<Text>,
    pub streak: Box<Text>,
}

pub struct Label {
    pub dimensions: Layout,
    pub text: Box<Text>,
    pub size: TextSize,
}
pub struct SongsTheme {
    pub bg: Image,
    pub song: Label,
    pub order: Label,
    pub has_hiscore: Label,
    pub hiscores: Label,
}
pub struct ProgressBar {
    pub dimensions: Layout,
    pub gauge: Gauge,
    pub bar: Image,
    pub bg: Image,
    pub(super) contrast: Option<f32>,
}
pub struct SingTheme {
    pub bg: Image,
    pub bg_top: Image,
    pub bg_bottom: Image,
    pub lyrics_now: Label,
    pub lyrics_next: Label,
    pub timer: Label,
    pub songinfo: Label,
}
pub struct AudioDevicesTheme {
    pub bg: Image,
    pub device: Label,
    pub device_bg: Image,
    pub comment: Label,
    pub comment_bg: Image,
    pub back_h: Image,
}
pub struct InstrumentMenuTheme {
    pub bg: Image,
    pub back_h: Image,
    pub options: Box<MenuLabels>,
    pub option_selected: Label,
    pub comment: Label,
}
pub struct PlaylistScreenTheme {
    pub bg: Image,
    pub options: Box<MenuLabels>,
    pub option_selected: Label,
    pub time_selected: Label,
    pub comment: Label,
    pub short_comment: Label,
    pub comment_bg: Image,
    pub short_comment_bg: Image,
}

pub struct Strip {
    pub first: usize,
    pub count: usize,
}
#[derive(Default)]
pub struct WaveMesh {
    pub vertices: Vec<Vertex>,
    pub strips: Vec<Strip>,
}
pub struct Star {
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub zoom: f32,
}
#[derive(Default)]
pub struct Bar {
    pub vertices: [Vertex; 8],
}
pub(super) enum StaffDraw {
    Bars {
        golden: bool,
        range: std::ops::Range<usize>,
        power: f32,
    },
    Freestyle {
        strip: Freestyle,
        power: f32,
    },
}
pub struct Award {
    pub star: Star,
    pub color: StarColor,
}
#[derive(Default)]
pub struct StaffFrame {
    pub view: View,
    pub alpha: f32,
    pub wave_width: f32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub texture_top: f32,
    pub texture_bottom: f32,
    pub(super) draws: Vec<StaffDraw>,
    pub(super) bars: Vec<[Vertex; 8]>,
    pub(super) first: Vec<i32>,
    pub(super) counts: Vec<i32>,
    pub stars: Vec<Award>,
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum SingerPosition {
    Full,
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Rank {
    Hidden,
    Perfect,
    Excellent,
    Great,
    Good,
    Ok,
}

pub struct ScoreLayout {
    pub icon_x: f32,
    pub icon_y: f32,
    pub icon_size: f32,
    pub score_x: f32,
    pub score_size: f32,
    pub y: f32,
    pub rank_x: f32,
    pub rank_y: f32,
    pub rank_size: f32,
    pub rank_alpha: f32,
    pub rank: Rank,
    pub align_right: bool,
    pub center_y: bool,
}

#[derive(Clone, Copy)]
pub struct LyricLayout {
    pub width: f32,
    pub y: f32,
    pub bottom: bool,
    pub spacing: f32,
}

#[derive(Default)]
pub struct Line {
    pub width: f32,
    pub start: usize,
    pub current: bool,
    pub bottom: bool,
    pub y: f32,
    pub alpha: f32,
    pub offset: f32,
    pub first_lift_px: f32,
    pub zoom: Vec<f32>,
}
