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
pub use frame::{Outcome, place_hud};
pub(crate) use frame::{prepare_stage, render_stage, stage_event};
use pass::StagePass;
pub(crate) use pass::StageUpdate;
mod load;
mod screen;
pub(crate) use controls::stage_input;
pub use controls::{join_attempt, shortcut_edit};
use load::enter;
pub use load::{Load, Loading};
pub(crate) use screen::{leave_stage, load_stage};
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
    ffi::{DevType, NavButton},
};
use presentation::Timers;
pub use presentation::{backdrop, setup_delay, singer_position, voice_menu, voices};
use std::collections::HashMap;
pub use views::{PlayerScore, VocalViews, player_score};

pub mod ffi {
    pub(crate) use crate::menu::ffi::PanelHost;
    pub use crate::{
        assets::Backgrounds,
        devices::Session,
        game::{Banners, Desktop, ffi::ScreenInput},
        graph::ffi::{Painter, Window},
        input::{
            Router,
            ffi::{Action, Claim, DevType, NavButton},
        },
        library::ffi::Chart,
        menu::ffi::Caption as MenuCaption,
        playback::{Inputs, Output},
        playlist::{NowPlaying, Queue},
        scores::{Board, Store},
        settings::Registry,
    };
    use std::pin::Pin;

    pub struct LoadText {
        pub camera: String,
        pub video: String,
        pub notes: String,
        pub menu: String,
        pub complete: String,
        pub broken: String,
        pub instrumental: String,
    }

    pub struct MixInputs<'a> {
        pub chart: &'a mut Chart,
        pub output: &'a Output,
    }

    pub struct TimerInputs<'a> {
        pub chart: &'a Chart,
        pub output: &'a Output,
        pub microphones: usize,
    }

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
        Suppress,
        Synth,
        Vocals,
        Karaoke,
        Text,
        Pitch,
        Webcam,
        VideoEarlier,
        VideoLater,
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
    pub struct Transition {
        pub begin: bool,
        pub broken: bool,
        pub screen: String,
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
    }

    #[derive(Copy, Clone)]
    pub struct VocalFrame {
        pub scene: VocalScene,
        pub difficulty: u32,
        pub pitch: bool,
    }

    pub struct BandCanvas<'a> {
        pub window: Pin<&'a mut Window>,
        pub frame: BandFrame<'a>,
    }

    pub struct BandFrame<'a> {
        pub painter: &'a Painter,
        pub output: &'a Output,
        pub chart: &'a Chart,
        pub desktop: &'a Desktop,
        pub banners: &'a mut Banners,
        pub version: &'a str,
    }
}

use ffi::*;

#[derive(Default)]
pub struct Stage {
    frame_settings: std::cell::OnceCell<frame::FrameSettings>,
    loading: Option<Loading>,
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
    pub fn clear_views(&mut self) {
        self.results = None;
        self.instruments.clear();
        self.singers.clear();
        self.visuals.clear_views();
    }

    pub fn reset(&mut self) {
        self.frame_settings.take();
        self.clear_views();
        self.visuals.release_theme();
        self.loading = None;
        self.menu = menu::StageMenu::default();
        self.fading = false;
        self.notes = None;
        self.levels.clear();
        self.labels.clear();
        self.streams.clear();
        // The alternating autoplay message persists between songs.
    }

    fn set_voice(&mut self, syllables: &[crate::charts::ffi::SungNote]) {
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
            if !matches!(nav, B::START | B::CANCEL) {
                return Command::Ignore;
            }
            if !self.fading && p.playing && !p.paused {
                self.fading = true;
                return Command::Fade;
            }
            return Command::Advance;
        }
        if nav == B::CANCEL && p.time < 1.0 {
            return if p.menu {
                self.move_menu(Command::Last);
                Command::Last
            } else if p.autoplay {
                Command::Songs
            } else {
                Command::Playlist
            };
        }
        if !participant && matches!(nav, B::PAUSE | B::CANCEL) && !p.paused && !p.menu {
            return Command::Open;
        }
        if p.menu {
            let command = match nav {
                B::START => Command::Select,
                B::LEFT if self.adjustable() => Command::Decrease,
                B::RIGHT if self.adjustable() => Command::Select,
                B::LEFT | B::UP => Command::Previous,
                B::RIGHT | B::DOWN => Command::Next,
                _ => Command::Ignore,
            };
            self.move_menu(command);
            return command;
        }
        if nav == B::START && !p.paused {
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
            DevType::DANCEPAD => self.dance,
            DevType::GUITAR => self.guitars,
            DevType::DRUMS => self.drums,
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
        (DevType::DANCEPAD, input::DANCEPAD_UP)
        | (DevType::GUITAR, input::GUITAR_GREEN)
        | (DevType::DRUMS, input::DRUMS_KICK) => Join::Accept,
        (DevType::GUITAR, input::GUITAR_WHAMMY | input::GUITAR_GODMODE) => previous,
        (DevType::GUITAR | DevType::DANCEPAD | DevType::DRUMS, _) => Join::Hint,
        _ => previous,
    }
}

pub fn shortcut(scancode: u32, shift: bool, dance: bool) -> Shortcut {
    use Shortcut as S;
    match scancode {
        6 => S::Suppress,
        22 => S::Synth,
        25 => S::Vocals,
        14 => S::Karaoke,
        11 => S::Text,
        26 => S::Pitch,
        4 => S::Webcam,
        54 => S::VideoEarlier,
        55 => S::VideoLater,
        45 => S::RoundTripDown,
        46 => S::RoundTripUp,
        47 => S::ControllerEarlier,
        48 => S::ControllerLater,
        74 if !dance => S::Home,
        80 if !dance => S::Backward,
        79 => S::Forward,
        21 if shift => S::Reload,
        21 => S::Restart,
        _ => S::Ignore,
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

pub fn lane(index: usize, count: usize) -> Lane {
    let width = (1.0 / count as f64).min(0.5);
    let offset = 0.5 + index as f32 - 0.5 * count as f32;
    Lane {
        center: (f64::from(offset) * width) as f32,
        width: width as f32,
    }
}

pub fn help_alpha(time: f64) -> f32 {
    (-1.0 - 2.0 * time).clamp(0.0, 1.0) as f32
}
