//! Singing screen transitions and stream levels. The host samples the audio
//! clock, renders widgets and invokes the requested playback operations.
type StageResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

mod host;
pub(crate) use host::Host;
#[cfg(test)]
mod stage_tests;

mod band;
pub use band::Band;
use band::play_stage;
mod controls;
mod frame;
mod pass;
pub use frame::Outcome;
pub(crate) use frame::place_hud;
pub(crate) use frame::{prepare_stage, render_stage, stage_event};
use pass::StagePass;
pub(crate) use pass::StageUpdate;
mod load;
mod screen;
pub(crate) use controls::join_attempt;
pub(crate) use controls::stage_input;
pub(crate) use load::Start;
pub(crate) use screen::{leave_stage, load_stage, run_stage};
mod menu;
mod navigation;
use navigation::{advance, select_menu, stage_action};
mod mix;
use mix::Level;
pub use mix::Stream;
mod presentation;
mod views;
mod visuals;
use crate::input::{
    self,
    types::{DevType, NavButton},
};
use presentation::Timers;
pub(crate) use presentation::singer_position;
pub use presentation::{backdrop, voice_menu, voices};
use std::collections::HashMap;
pub(crate) use views::player_score;
pub use views::{PlayerScore, VocalViews};

pub mod types {
    pub(crate) use crate::menu::types::PanelHost;
    pub(crate) use crate::{
        assets::Backgrounds,
        devices::Session,
        game::{Banners, Desktop, types::ScreenInput},
        graph::{DrawGuard, DrawState, types::Painter},
        input::{
            Router,
            types::{Action, Claim},
        },
        library::types::Chart,
        menu::types::Caption as MenuCaption,
        playback::{Inputs, Output},
        playlist::Queue,
        scores::Board,
        settings::Registry,
    };

    #[derive(Debug, Copy, Clone)]
    pub struct Span {
        pub begin: f64,
        pub end: f64,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Phase {
        Normal,
        Break,
        Finished,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Command {
        Ignore,
        Fade,
        Advance,
        Last,
        Songs,
        Playlist,
        Open,
        Previous,
        Next,
        Decrease,
        Select,
        Start,
        Grade,
        Skip,
    }
    #[derive(Debug, Default, Copy, Clone)]
    pub struct Playback {
        pub time: f64,
        pub paused: bool,
        pub playing: bool,
        pub results: bool,
        pub menu: bool,
        pub autoplay: bool,
    }
    #[derive(Debug, Default, Copy, Clone)]
    pub struct Tracks {
        pub dance: bool,
        pub guitars: bool,
        pub drums: bool,
    }
    #[derive(Debug, PartialEq, Eq)]
    pub struct Control {
        pub command: Command,
        pub try_join: bool,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Join {
        Ignore,
        Accept,
        Hint,
    }
    #[derive(Debug, Default, Copy, Clone)]
    pub struct Grading {
        pub karaoke: bool,
        pub controllers: bool,
        pub has_tracks: bool,
        pub length: f64,
        pub empty: bool,
        pub timeout: bool,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Prompt {
        None,
        Skip,
        Autoplay,
        Grading,
        Prepare,
        Choose,
    }
    #[derive(Debug, Default, Copy, Clone)]
    pub struct Scene {
        pub playback: Playback,
        pub length: f64,
        pub karaoke: bool,
        pub instruments: bool,
        pub singers: bool,
        pub microphones: bool,
    }

    pub struct Hud {
        pub scene: Scene,
        pub controllers: bool,
        pub phase: Phase,
        pub timer: Timer,
    }

    #[derive(Default)]
    pub struct Prompts {
        pub skip: String,
        pub autoplay: String,
        pub grading: String,
        pub prepare: String,
        pub choose: String,
        pub dance_join: [String; 2],
        pub guitar_join: [String; 2],
        pub drum_join: [String; 2],
    }

    pub struct Caption {
        pub prompt: Prompt,
        pub restart_timer: bool,
    }
    pub struct Timer {
        pub seconds: u32,
        pub progress: f32,
        pub ready: bool,
    }
    pub struct Lane {
        pub center: f32,
        pub width: f32,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum BandAction {
        None,
        Help,
        TogglePause,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Shortcut {
        Ignore,
        CycleAudio,
        GenerateOffVocal,
        Suppress,
        Synth,
        Vocals,
        Karaoke,
        Text,
        LyricShadow,
        Pitch,
        Webcam,
        VideoEarlier,
        VideoLater,
        AdjustGap(i32),
        ResetGap,
        RoundTripDown,
        RoundTripUp,
        ControllerEarlier,
        ControllerLater,
        Home,
        Backward,
        Forward,
        Reload,
        Restart,
    }

    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Voice {
        Default,
        Lead,
        Second,
        Together,
    }
    pub struct VoiceMenu {
        pub choose_mode: bool,
        pub start: bool,
        pub defaults: Vec<Voice>,
    }
    #[derive(Default)]
    pub struct Voices {
        pub layout_names: String,
        pub selected: Vec<u16>,
        pub visible: Vec<u16>,
        pub combined: bool,
    }
    #[derive(Debug, Default)]
    pub struct VoiceLabels {
        pub start: MenuCaption,
        pub quit: MenuCaption,
        pub duet: String,
        pub normal: String,
        pub mode_help: String,
        pub track_help: String,
    }
    #[derive(Debug, Default)]
    pub struct PauseLabels {
        pub resume: MenuCaption,
        pub restart: MenuCaption,
        pub skip: MenuCaption,
        pub abort: MenuCaption,
        pub quit: MenuCaption,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum MenuAction {
        Idle,
        Begin,
        Mode,
        Track,
        Leave,
        Resume,
        Restart,
        Skip,
        Abort,
        Quit,
    }
    pub struct StageRow {
        pub caption: MenuCaption,
        pub action: MenuAction,
        pub player: usize,
    }
    pub struct Backdrop {
        pub aspect: f32,
        pub fill: bool,
        pub fill_aspect: f32,
    }

    #[derive(Copy, Clone)]
    pub struct VocalScene {
        pub time: f64,
        pub paused: bool,
        pub instruments: bool,
        pub karaoke: u32,
        pub progressive: bool,
        pub lyric_wrap: bool,
        pub lyric_shadow: bool,
    }

    #[derive(Copy, Clone)]
    pub struct VocalFrame {
        pub scene: VocalScene,
        pub difficulty: u32,
        pub pitch: bool,
    }

    pub struct BandCanvas<'a> {
        pub window: DrawGuard<'a>,
        pub frame: BandFrame<'a>,
    }

    pub struct BandFrame<'a> {
        pub painter: &'a Painter,
        pub output: &'a Output,
        pub chart: crate::library::ChartRead<'a>,
        pub desktop: &'a Desktop,
        pub banners: &'a Banners,
        pub version: &'a str,
    }
}

use types::*;

#[derive(Default)]
pub struct Stage {
    gap: crate::playback::SongGap,
    frame_settings: std::cell::OnceCell<frame::FrameSettings>,
    ready: bool,
    menu: menu::StageMenu,
    timers: Timers,
    prompts: Prompts,
    clock: String,
    song_info: String,
    interacted: bool,
    notes: Option<Vec<Span>>,
    fading: bool,
    show_autoplay: bool,
    levels: HashMap<String, Level>,
    labels: HashMap<String, String>,
    streams: Vec<Stream>,
    instruments: Band,
    singers: VocalViews,
    visuals: visuals::Visuals,
    media: crate::graph::Media,
    results: Option<Box<crate::scores::ScorePanel>>,
}

pub fn stage() -> Box<Stage> {
    Box::default()
}

impl Stage {
    pub fn singers(&mut self) -> &mut VocalViews {
        &mut self.singers
    }

    // Drop views before releasing the background and the song's notes.
    pub(crate) fn clear_views(&mut self) {
        self.results = None;
        self.instruments.clear();
        self.singers.clear();
        self.visuals.clear_views();
    }

    pub fn reset(&mut self) {
        self.frame_settings.take();
        self.clear_views();
        self.visuals.release_theme();
        self.ready = false;
        self.menu = menu::StageMenu::default();
        self.fading = false;
        self.notes = None;
        self.gap = Default::default();
        self.levels.clear();
        self.labels.clear();
        self.streams.clear();
        // The alternating autoplay message persists between songs.
    }

    fn set_voice(&mut self, syllables: &[crate::charts::types::SungNote]) {
        self.set_notes(
            syllables
                .iter()
                .map(|n| Span {
                    begin: n.begin,
                    end: n.end,
                })
                .collect(),
        );
    }

    pub fn set_notes(&mut self, notes: Vec<Span>) {
        self.notes = Some(notes);
    }

    pub fn phase(&self, time: f64, menu: bool) -> Phase {
        // An instrumental chart and a vocal track with zero notes differ.
        let Some(notes) = &self.notes else {
            return Phase::Normal;
        };
        if menu {
            return Phase::Normal;
        }
        let time = time - self.gap.seconds();
        let next = notes.partition_point(|n| n.end < time);
        match notes.get(next) {
            None => Phase::Finished,
            Some(n) if n.begin > time + 4.0 => Phase::Break,
            _ => Phase::Normal,
        }
    }

    pub fn navigation(&mut self, p: Playback, nav: NavButton, participant: bool) -> Command {
        use NavButton as B;
        if p.results {
            if !matches!(nav, B::Start | B::Cancel) {
                return Command::Ignore;
            }
            if !self.fading && p.playing && !p.paused {
                self.fading = true;
                return Command::Fade;
            }
            return Command::Advance;
        }
        if nav == B::Cancel && p.time < 1.0 {
            return if p.menu {
                self.move_menu(Command::Last);
                Command::Last
            } else if p.autoplay {
                Command::Songs
            } else {
                Command::Playlist
            };
        }
        if !participant && matches!(nav, B::Pause | B::Cancel) && !p.paused && !p.menu {
            return Command::Open;
        }
        if p.menu {
            let command = match nav {
                B::Start => Command::Select,
                B::Left if self.adjustable() => Command::Decrease,
                B::Right if self.adjustable() => Command::Select,
                B::Left | B::Up => Command::Previous,
                B::Right | B::Down => Command::Next,
                _ => Command::Ignore,
            };
            self.move_menu(command);
            return command;
        }
        if nav == B::Start && !p.paused {
            Command::Start
        } else {
            Command::Ignore
        }
    }

    pub fn outcome(&mut self, p: Playback, g: Grading, phase: Phase) -> Outcome {
        if g.karaoke && !g.controllers {
            return if p.playing {
                Outcome::Continue
            } else {
                Outcome::Playlist
            };
        }
        if !p.results {
            let tail = if g.has_tracks { 0.2 } else { 3.0 };
            return if !p.playing || (phase == Phase::Finished && g.length - p.time <= tail) {
                Outcome::Grade
            } else {
                Outcome::Continue
            };
        }
        if !p.playing && (self.fading || g.empty) {
            return Outcome::Advance;
        }
        if g.empty {
            return Outcome::Continue;
        }
        if g.timeout && !p.paused && !self.fading {
            if !p.playing {
                return Outcome::Advance;
            }
            self.fading = true;
            return Outcome::Fade;
        }
        Outcome::Draw
    }

    pub fn caption(
        &mut self,
        phase: Phase,
        karaoke: bool,
        autoplay: bool,
        microphones: bool,
        expired: bool,
    ) -> Caption {
        let prompt = match phase {
            Phase::Break => Prompt::Skip,
            Phase::Finished if autoplay && (karaoke || self.show_autoplay) => Prompt::Autoplay,
            Phase::Finished if !karaoke && microphones => Prompt::Grading,
            Phase::Finished if !karaoke && autoplay => Prompt::Prepare,
            Phase::Finished if !karaoke => Prompt::Choose,
            _ => Prompt::None,
        };
        let restart_timer = phase == Phase::Finished && !karaoke && autoplay && expired;
        if restart_timer {
            self.show_autoplay = !self.show_autoplay;
        }
        Caption {
            prompt,
            restart_timer,
        }
    }
}

impl Tracks {
    pub fn participates(&self, device: DevType) -> bool {
        match device {
            DevType::DancePad => self.dance,
            DevType::Guitar => self.guitars,
            DevType::Drums => self.drums,
            _ => false,
        }
    }
}

/// A wrong button in a batch takes precedence over a valid join. Whammy
/// and GodMode are neutral so that a resting guitar can still join.
pub fn join(device: DevType, button: u32, previous: Join) -> Join {
    if previous == Join::Hint {
        return previous;
    }
    match (device, button) {
        (DevType::DancePad, input::DANCEPAD_UP)
        | (DevType::Guitar, input::GUITAR_GREEN)
        | (DevType::Drums, input::DRUMS_KICK) => Join::Accept,
        (DevType::Guitar, input::GUITAR_WHAMMY | input::GUITAR_GODMODE) => previous,
        (DevType::Guitar | DevType::DancePad | DevType::Drums, _) => Join::Hint,
        _ => previous,
    }
}

pub fn shortcut(scancode: u32, shift: bool, dance: bool) -> Shortcut {
    use sdl2::keyboard::Scancode;
    let Some(key) = Scancode::from_i32(scancode as i32) else {
        return Shortcut::Ignore;
    };
    match key {
        Scancode::B if shift => Shortcut::GenerateOffVocal,
        Scancode::B => Shortcut::CycleAudio,
        Scancode::C => Shortcut::Suppress,
        Scancode::S => Shortcut::Synth,
        Scancode::V => Shortcut::Vocals,
        Scancode::K => Shortcut::Karaoke,
        Scancode::H => Shortcut::Text,
        Scancode::L => Shortcut::LyricShadow,
        Scancode::W => Shortcut::Pitch,
        Scancode::A => Shortcut::Webcam,
        Scancode::Comma => Shortcut::VideoEarlier,
        Scancode::Period => Shortcut::VideoLater,
        Scancode::F5 => Shortcut::AdjustGap(if shift { -100 } else { -10 }),
        Scancode::F6 => Shortcut::AdjustGap(if shift { 100 } else { 10 }),
        Scancode::F7 => Shortcut::ResetGap,
        Scancode::Minus => Shortcut::RoundTripDown,
        Scancode::Equals => Shortcut::RoundTripUp,
        Scancode::LeftBracket => Shortcut::ControllerEarlier,
        Scancode::RightBracket => Shortcut::ControllerLater,
        Scancode::Home if !dance => Shortcut::Home,
        Scancode::Left if !dance => Shortcut::Backward,
        Scancode::Right => Shortcut::Forward,
        Scancode::R if shift => Shortcut::Reload,
        Scancode::R => Shortcut::Restart,
        _ => Shortcut::Ignore,
    }
}

pub fn skip(time: f64, next_lyrics: &[f64]) -> f64 {
    skip_to(time, next_lyrics.iter().copied())
}

fn skip_to(time: f64, next_lyrics: impl Iterator<Item = f64>) -> f64 {
    if time < 0.0 {
        return 0.0;
    }
    let delta = next_lyrics
        .map(|begin| begin - 3.0 - time)
        .fold(f64::INFINITY, f64::min);
    if delta.is_finite() && delta > 0.0 {
        delta
    } else {
        f64::NAN
    }
}

pub fn timer(time: f64, length: f64) -> Timer {
    // Preloading publishes NaN until a stream is ready.
    let seconds = if time < 0.0 {
        0.0
    } else if time > length {
        length
    } else {
        time
    };
    let progress = (time / length).clamp(0.0, 1.0);
    Timer {
        seconds: seconds as u32,
        ready: !progress.is_nan(),
        progress: if progress.is_nan() {
            0.0
        } else {
            progress as f32
        },
    }
}

pub(crate) fn lane(index: usize, count: usize) -> Lane {
    let width = (1.0 / count as f64).min(0.5);
    let offset = 0.5 + index as f32 - 0.5 * count as f32;
    Lane {
        center: (f64::from(offset) * width) as f32,
        width: width as f32,
    }
}

pub(crate) fn help_alpha(time: f64) -> f32 {
    (-1.0 - 2.0 * time).clamp(0.0, 1.0) as f32
}
