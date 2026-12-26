//! Menu commands, navigation state and row geometry shared by the screens.
#[derive(Clone, Debug, Default)]
pub struct Caption {
    pub name: String,
    pub comment: String,
}
pub(crate) enum ItemKind {
    Group,
    Screen(String),
    Setting(crate::settings::Binding),
    Quit,
}

pub(crate) struct IntroItem {
    pub caption: Caption,
    pub kind: ItemKind,
    pub image: usize,
    pub enabled: bool,
}

pub(crate) enum IntroCommand {
    Idle,
    Pause,
    Enter(String),
    Activate(String),
    Change(crate::settings::Binding, i32),
    Quit,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Idle,
    Activate,
    Decrease,
    Pause,
    ReturnHome,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Ignore,
    Save,
    Reset,
}
#[derive(Debug)]
pub struct SettingsKey {
    pub action: Shortcut,
    pub system: bool,
}
#[derive(Debug)]
pub struct State {
    pub open: bool,
    pub parents: Vec<u32>,
    pub selected: u32,
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Style {
    Intro,
    Playlist,
    Paths,
    Audio,
}
#[derive(Copy, Clone, Default, Debug)]
pub struct Row {
    pub index: usize,
    pub selected: bool,
    pub y: f32,
}
#[derive(Default, Debug)]
pub struct Layout {
    pub rows: [Row; 13],
    pub count: usize,
    pub x: f32,
    pub margin: f32,
    pub alpha: f32,
    pub highlight: f32,
    pub value_y: f32,
}

pub struct Overlay {
    pub x: f32,
    pub y: f32,
    pub step: f32,
    pub height: f32,
    pub next_width: f32,
}
