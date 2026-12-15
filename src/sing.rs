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

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "sing")]
pub mod ffi {
    impl UniquePtr<StageHost> {}
    extern "C++" {
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Item = crate::settings::ffi::Item;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
        #[namespace = "library"]
        type ChartText = crate::library::ffi::ChartText;
        include!("performous-core/src/charts.rs.h");
        #[namespace = "charts"]
        type VocalParts = crate::charts::ffi::VocalParts;
        include!("performous-core/src/assets.rs.h");
        #[namespace = "assets"]
        type Backgrounds = crate::assets::Backgrounds;
        include!("performous-core/src/game.rs.h");
        #[namespace = "desktop"]
        type ScreenInput<'a> = crate::game::ffi::ScreenInput<'a>;
        #[namespace = "desktop"]
        type Banners = crate::game::Banners;
        include!("performous-core/src/playlist.rs.h");
        #[namespace = "playlist"]
        type Queue = crate::playlist::Queue;
        #[namespace = "playlist"]
        type NowPlaying = crate::playlist::NowPlaying;
        include!("performous-core/src/menu.rs.h");
        #[namespace = "menus"]
        #[cxx_name = "Caption"]
        type MenuCaption = crate::menu::ffi::Caption;
        #[namespace = "highscores"]
        type Board = crate::scores::Board;
        #[namespace = "highscores"]
        type Store = crate::scores::Store;
        #[namespace = "devices"]
        type Session = crate::devices::Session;
        #[namespace = "microphone"]
        type Inputs = crate::playback::Inputs;
        include!("performous-core/src/graph.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[namespace = "vocals"]
        type Singers = crate::playback::Singers;
        #[namespace = ""]
        type Window = crate::graph::ffi::Window;
        include!("performous-core/src/input.rs.h");
        #[namespace = "input"]
        type DevType = crate::input::ffi::DevType;
        #[namespace = "input"]
        type NavButton = crate::input::ffi::NavButton;
        #[namespace = "input"]
        type Action = crate::input::ffi::Action;
        #[namespace = "input"]
        type Claim = crate::input::ffi::Claim;
        #[namespace = "input"]
        type Router = crate::input::Router;
    }

    struct LoadText {
        camera: String,
        video: String,
        notes: String,
        menu: String,
        complete: String,
        broken: String,
        instrumental: String,
    }

    struct MixInputs<'a> {
        chart: &'a mut Chart,
        output: &'a Output,
    }

    struct StageResources<'a> {
        painter: &'a Painter,
        chart: &'a mut Chart,
        audio: &'a Session,
        store: &'a mut Store,
        queue: &'a Queue,
        banners: &'a mut Banners,
        labels: &'a Labels,
    }

    struct StageCanvas<'a> {
        painter: &'a Painter,
        window: Pin<&'a mut Window>,
        chart: &'a Chart,
        backgrounds: &'a mut Backgrounds,
        audio: &'a Session,
        store: &'a mut Store,
    }

    struct ChartLoad<'a> {
        chart: &'a mut Chart,
        locale: &'a ChartText,
    }

    struct TimerInputs<'a> {
        chart: &'a Chart,
        output: &'a Output,
        settings: &'a Registry,
        microphones: usize,
    }

    struct VocalScoring<'a> {
        singers: &'a mut Singers,
        vocals: &'a mut VocalParts,
    }

    // SAFETY: The adapter lends disjoint chart, audio, score and display
    // resources for one operation. All borrows end before another call
    // can replace a chart or change the current screen.
    unsafe extern "C++" {
        include!("stagehost.hh");
        include!("performous-core/src/profiles.rs.h");
        #[namespace = "profiles"]
        type SongScores<'a> = crate::profiles::ffi::SongScores<'a>;
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
        #[namespace = "playback"]
        type Output = crate::playback::Output;
        type StageHost;
        fn settings(self: &StageHost) -> &Registry;
        fn resources(self: Pin<&mut StageHost>) -> StageResources<'_>;
        fn canvas(self: Pin<&mut StageHost>) -> StageCanvas<'_>;
        fn scoring(self: Pin<&mut StageHost>) -> VocalScoring<'_>;
        fn timer_inputs(self: &StageHost) -> TimerInputs<'_>;
        fn chart(self: &StageHost) -> &Chart;
        fn output(self: &StageHost) -> &Output;
        fn progress(self: Pin<&mut StageHost>, message: &str, fraction: f32) -> Result<()>;
        fn camera_enabled(self: &StageHost) -> bool;
        fn chart_load(self: Pin<&mut StageHost>) -> ChartLoad<'_>;
        fn views(self: &StageHost) -> &Desktop;
        fn mix_inputs(self: Pin<&mut StageHost>) -> MixInputs<'_>;
        fn router(self: Pin<&mut StageHost>) -> &mut Router;
        fn painter(self: &StageHost) -> &Painter;
        fn band_canvas(self: Pin<&mut StageHost>) -> Result<BandCanvas<'_>>;
        fn song_scores(self: Pin<&mut StageHost>) -> SongScores<'_>;
        fn playing(self: Pin<&mut StageHost>) -> &mut NowPlaying;
    }

    #[derive(Debug, Copy, Clone)]
    struct Span {
        begin: f64,
        end: f64,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Phase {
        Normal,
        Break,
        Finished,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Command {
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
    struct Playback {
        time: f64,
        paused: bool,
        playing: bool,
        results: bool,
        menu: bool,
        autoplay: bool,
    }
    #[derive(Debug, Default, Copy, Clone)]
    struct Tracks {
        dance: bool,
        guitars: bool,
        drums: bool,
    }
    #[derive(Debug, PartialEq, Eq)]
    struct Control {
        command: Command,
        try_join: bool,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Join {
        Ignore,
        Accept,
        Hint,
    }
    #[derive(Debug, Default, Copy, Clone)]
    struct Grading {
        karaoke: bool,
        controllers: bool,
        has_tracks: bool,
        length: f64,
        empty: bool,
        timeout: bool,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Prompt {
        None,
        Skip,
        Autoplay,
        Grading,
        Prepare,
        Choose,
    }
    #[derive(Debug, Default, Copy, Clone)]
    struct Scene {
        playback: Playback,
        length: f64,
        karaoke: bool,
        instruments: bool,
        singers: bool,
        microphones: bool,
    }

    struct Hud {
        scene: Scene,
        controllers: bool,
        phase: Phase,
        timer: Timer,
    }

    #[derive(Default)]
    struct Prompts {
        skip: String,
        autoplay: String,
        grading: String,
        prepare: String,
        choose: String,
        dance_join: [String; 2],
        guitar_join: [String; 2],
        drum_join: [String; 2],
    }

    struct Caption {
        prompt: Prompt,
        restart_timer: bool,
    }
    struct Timer {
        seconds: u32,
        progress: f32,
        ready: bool,
    }
    struct Lane {
        center: f32,
        width: f32,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum BandAction {
        None,
        Help,
        TogglePause,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Shortcut {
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

    #[derive(Debug, PartialEq, Eq)]
    enum Voice {
        Default,
        Lead,
        Second,
        Together,
    }
    struct VoiceMenu {
        choose_mode: bool,
        start: bool,
        defaults: Vec<Voice>,
    }
    #[derive(Default)]
    struct Voices {
        layout_names: String,
        selected: Vec<u16>,
        visible: Vec<u16>,
        combined: bool,
    }
    #[derive(Debug, Default)]
    struct VoiceLabels {
        start: MenuCaption,
        quit: MenuCaption,
        duet: String,
        normal: String,
        mode_help: String,
        track_help: String,
    }
    #[derive(Debug, Default)]
    struct PauseLabels {
        resume: MenuCaption,
        restart: MenuCaption,
        skip: MenuCaption,
        abort: MenuCaption,
        quit: MenuCaption,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum MenuAction {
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
    struct Transition {
        begin: bool,
        broken: bool,
        screen: String,
    }
    struct StageRow {
        caption: MenuCaption,
        action: MenuAction,
        player: usize,
    }
    struct Backdrop {
        aspect: f32,
        fill: bool,
        fill_aspect: f32,
    }

    #[derive(Copy, Clone)]
    struct VocalScene {
        time: f64,
        paused: bool,
        instruments: bool,
        karaoke: u32,
        progressive: bool,
    }

    #[derive(Copy, Clone)]
    struct VocalFrame {
        scene: VocalScene,
        difficulty: u32,
        pitch: bool,
    }

    extern "C++" {
        #[namespace = "desktop"]
        type Desktop = crate::game::Desktop;
    }

    struct BandCanvas<'a> {
        window: Pin<&'a mut Window>,
        frame: BandFrame<'a>,
    }

    struct BandFrame<'a> {
        painter: &'a Painter,
        output: &'a Output,
        chart: &'a Chart,
        locale: &'a ChartText,
        desktop: &'a Desktop,
        banners: &'a mut Banners,
        version: &'a str,
    }
}

use ffi::*;

#[derive(Default)]
pub struct Stage {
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
