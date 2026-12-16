//! Menu navigation and the scrolling lists in the intro, path picker and playlist.
//! A submenu is addressed by its path from the root, never by a pointer into
//! the host's resizable vector of translated options.
mod folders;
mod screens;
pub(crate) use screens::{PanelKind, PanelScreen, panel_screen};
mod intro;
mod paint;
mod popup;
pub use popup::Popup;
mod preferences;
use preferences::paths_key;
use std::pin::Pin;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "menus")]
mod native {
    extern "C++" {
        include!("performous-core/src/game.rs.h");
        #[namespace = "desktop"]
        type Desktop = crate::game::Desktop;
        #[namespace = "desktop"]
        #[cfg(feature = "desktop-sdl")]
        type Drawing<'a> = crate::game::ffi::Drawing<'a>;
        #[namespace = "desktop"]
        type Banners = crate::game::Banners;
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
        #[namespace = "settings"]
        type LocaleHost = crate::settings::ffi::LocaleHost;
        include!("performous-core/src/devices.rs.h");
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
        include!("performous-core/src/graph.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[cfg(not(feature = "desktop-sdl"))]
        #[namespace = "notegraph"]
        type DrawState = crate::graph::DrawState;
        #[cfg(feature = "desktop-sdl")]
        #[namespace = "desktop_sdl"]
        type System = crate::sdl::System;
    }

    // Grading uses the live song. Player entry uses the song retained
    // when the results screen advanced, even if a new song is queued.
    struct StageState<'a> {
        painter: &'a Painter,
        performance: &'a mut Performance,
        locale: &'a ChartText,
        store: &'a mut Store,
        queue: &'a Queue,
        banners: &'a Banners,
        labels: &'a Labels,
        desktop: &'a Desktop,
        version: &'a str,
    }

    struct PanelHost<'a> {
        adapter: Pin<&'a mut PanelAdapter>,
        stage: StageState<'a>,
        discovery: &'a Discovery,
    }

    struct FrameResources<'a> {
        adapter: Pin<&'a mut PanelAdapter>,
        #[cfg(feature = "desktop-sdl")]
        system: &'a System,
        #[cfg(not(feature = "desktop-sdl"))]
        window: &'a mut DrawState,
        backgrounds: &'a mut Backgrounds,
    }
    impl UniquePtr<PanelAdapter> {}
    impl Box<Performance> {}

    // SAFETY: dispatch borrows the adapter exclusively for one action.
    // Its subsequent calls only lend separate fields (browser, SDL and
    // backgrounds), never the performance or history held by PanelHost.
    // The host releases its input batch before calling a screen. Only
    // the panel editing the active song can mutate its chart. The selected
    // shared pointer keeps it alive until the borrow ends, before any
    // further render, input or screen transition.
    unsafe extern "C++" {
        include!("introhost.hh");
        #[namespace = "assets"]
        type Backgrounds = crate::assets::Backgrounds;
        #[namespace = "playlist"]
        type Queue = crate::playlist::Queue;
        #[namespace = "playlist"]
        type NowPlaying = crate::playlist::NowPlaying;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
        #[namespace = "library"]
        type ChartText = crate::library::ffi::ChartText;
        include!("scorehost.hh");
        #[namespace = "highscores"]
        type Store = crate::scores::Store;
        type PanelAdapter;
        fn access(self: Pin<&mut PanelAdapter>) -> PanelHost<'_>;
        fn edit_chart(playing: &mut NowPlaying) -> Result<&mut Chart>;
        fn painter(self: &PanelAdapter) -> &Painter;
        #[cxx_name = "panel_frame"]
        fn frame_resources(self: Pin<&mut PanelAdapter>) -> FrameResources<'_>;
        #[cfg(feature = "desktop-sdl")]
        fn drawing(self: Pin<&mut PanelAdapter>) -> Drawing<'_>;
        fn ticks(self: &PanelAdapter) -> u32;
        #[cfg(feature = "webserver")]
        fn status_text(self: Pin<&mut PanelAdapter>) -> Result<Vec<u8>>;
        fn catalog(self: Pin<&mut PanelAdapter>) -> Result<UniquePtr<LocaleHost>>;
    }

    extern "Rust" {
        #[derive(ExternType)]
        type Performance;
        #[cfg(feature = "native-tests")]
        fn idle_performance() -> Box<Performance>;
        fn playing(self: &mut Performance) -> &mut NowPlaying;
    }
}

mod model;

pub mod ffi {
    pub(crate) use super::PanelFrame;
    pub use super::model::*;
    pub(crate) use super::native::{
        Banners, Chart, ChartText, Discovery, Labels, NowPlaying, Painter, PanelAdapter, PanelHost,
        Store,
    };
    pub use crate::devices::Session;
    pub use crate::game::ffi::ScreenInput;
    pub(crate) use crate::graph::DrawState;
    pub use crate::input::ffi::{Action as Navigation, NavButton};
    pub use crate::settings::ffi::{Item, Menu};
}

use crate::{animation::Animation, input::ffi::NavButton};
use ffi::{Action, Layout, Row, ScreenInput, SettingsKey, Shortcut, State, Style};

pub struct Intro {
    theme: Option<Box<crate::graph::IntroTheme>>,
    images: Option<[crate::graph::Image; 4]>,
    nav: State,
    pages: Vec<Vec<ffi::IntroItem>>,
    bindings: Vec<(String, crate::settings::Binding)>,
    first: bool,
    selection: Animation,
    depth: Animation,
    timeout: Animation,
    showing: bool,
    notice_access: u32,
    width: f32,
}

pub fn intro() -> Box<Intro> {
    Box::new(Intro {
        theme: None,
        images: None,
        nav: state(),
        pages: Vec::new(),
        bindings: Vec::new(),
        first: true,
        selection: Animation::new(0.0, 10.0),
        depth: Animation::new(0.0, 3.0),
        timeout: Animation::new(0.0, 1.0),
        showing: false,
        notice_access: 0,
        width: 0.,
    })
}

impl Intro {
    pub fn start(&mut self, playback: bool) -> bool {
        self.nav = state();
        self.selection = Animation::new(0.0, 10.0);
        self.depth = Animation::new(0.0, 3.0);
        std::mem::take(&mut self.first) && !playback
    }

    pub fn target(&mut self, selection: u32, depth: u32) {
        self.selection.target = f64::from(selection);
        self.depth.target = f64::from(depth);
    }

    pub fn selection(&self) -> f64 {
        self.selection.get()
    }
    pub fn depth(&self) -> f64 {
        self.depth.get()
    }

    pub fn notice(&mut self, access: u32) -> bool {
        // This timeout survives leaving the intro, including while disabled.
        if self.timeout.get() == 0.0 {
            self.showing = !self.showing;
            self.timeout.value.set(5.0);
        }
        matches!(access, 1 | 2) && self.showing
    }
}

pub fn rotation(ticks: u32) -> f32 {
    let fraction = (f64::from(ticks % 20000) / 20000.0) as f32;
    (std::f64::consts::TAU * f64::from(fraction)) as f32
}

pub fn practice_action(button: NavButton) -> Action {
    match button {
        NavButton::CANCEL | NavButton::START => Action::ReturnHome,
        NavButton::PAUSE => Action::Pause,
        _ => Action::Idle,
    }
}

pub fn settings_key(style: Style, depth: u32, event: &ScreenInput<'_>) -> SettingsKey {
    let enabled =
        matches!(style, Style::Paths | Style::Audio) || (style == Style::Intro && depth > 0);
    let action = match event.code {
        _ if !enabled || !event.modified => Shortcut::Ignore,
        21 => Shortcut::Reset,                         // SDL_SCANCODE_R
        22 if style != Style::Audio => Shortcut::Save, // SDL_SCANCODE_S
        _ => Shortcut::Ignore,
    };
    SettingsKey {
        action,
        system: event.alt,
    }
}

pub fn state() -> State {
    State {
        open: true,
        parents: Vec::new(),
        selected: 0,
    }
}

impl State {
    pub fn navigate(&mut self, style: Style, button: NavButton, count: usize) -> Action {
        use NavButton as B;
        if style != Style::Intro && style != Style::Paths {
            return Action::Idle;
        }
        let intro = style == Style::Intro;
        let editing = intro && self.parents.len() >= 2;
        match button {
            B::CANCEL if !intro => return Action::ReturnHome,
            B::CANCEL if self.parents.is_empty() => self.last(count),
            B::CANCEL => self.back(),
            B::PAUSE => return Action::Pause,
            B::START => return Action::Activate,
            B::LEFT if editing => return Action::Decrease,
            B::RIGHT if editing => return Action::Activate,
            B::LEFT if intro => self.step(-1, count),
            B::RIGHT if intro => self.step(1, count),
            // Menu::move only used the sign, even for the folder picker's +/-5.
            B::UP | B::MOREUP => self.step(-1, count),
            B::DOWN | B::MOREDOWN => self.step(1, count),
            _ => {}
        }
        Action::Idle
    }

    pub fn reset(&mut self) {
        self.parents.clear();
        self.selected = 0;
    }

    pub fn step(&mut self, direction: i32, count: usize) {
        if direction < 0 {
            self.selected = self.selected.saturating_sub(1);
        } else if direction > 0 {
            self.select(self.selected.saturating_add(1), count);
        }
    }

    pub fn select(&mut self, index: u32, count: usize) {
        if (index as usize) < count {
            self.selected = index;
        }
    }

    pub fn last(&mut self, count: usize) {
        self.selected = count.saturating_sub(1).try_into().unwrap_or(u32::MAX);
    }

    pub fn enter(&mut self, children: usize) {
        if children > 0 {
            self.parents.push(self.selected);
            self.selected = 0;
        }
    }

    pub fn back(&mut self) {
        if let Some(parent) = self.parents.pop() {
            self.selected = parent;
        } else {
            self.open = false;
        }
    }

    pub fn layout(
        &self,
        style: Style,
        count: usize,
        show_value: bool,
        depth_animation: f64,
        selection_animation: f64,
    ) -> Layout {
        let (slots, x, margin, top, step, selected_step) = match style {
            Style::Playlist => (7, -0.35, 0.04, -0.15_f32, 0.05, 0.049),
            Style::Paths => (13, -0.45, 0.04, -0.15, 0.03, 0.03),
            _ => (5, -0.35, 0.03, -0.1, 0.065, 0.065),
        };
        let depth = self.parents.len();
        let selected = self.selected as usize;
        // Level two reserves an extra line for the current config value.
        // A list exactly as long as the viewport always starts at zero.
        let first = if count > slots {
            selected
                .saturating_sub(1)
                .min(count - slots + usize::from(depth == 2))
        } else {
            0
        };
        let cursor = (selection_animation - first as f64).max(0.0);
        let mut layout = Layout {
            x,
            margin,
            alpha: (1.0 - (depth_animation - depth as f64).abs().min(1.0)) as f32,
            highlight: (f64::from(top)
                + cursor
                    * if style == Style::Paths {
                        f64::from(0.08_f32)
                    } else {
                        0.065
                    }) as f32,
            value_y: (-0.1
                + (cursor + 1.0)
                    * if style == Style::Playlist {
                        0.08
                    } else {
                        0.065
                    }) as f32,
            ..Layout::default()
        };
        let mut slot = 0;
        for index in first..count {
            if slot >= slots {
                break;
            }
            let selected = index == selected;
            layout.rows[layout.count] = Row {
                index,
                selected,
                y: top + slot as f32 * if selected { selected_step } else { step },
            };
            layout.count += 1;
            slot += 1 + usize::from(selected && show_value && style != Style::Paths);
        }
        layout
    }
}

// The backdrop is drawn before the text is measured. A new widest label
// affects horizontal centering on the following frame.
pub fn overlay(width: f32, text_height: f32, count: usize) -> ffi::Overlay {
    let step = text_height * 0.85;
    let height = count as f32 * step + step;
    ffi::Overlay {
        x: -width * 0.5 + step,
        y: -height * 0.5 + step,
        step,
        height,
        next_width: 0.0,
    }
}

impl ffi::Overlay {
    pub fn measure(&mut self, width: f32) {
        self.next_width = self.next_width.max(width + 2.0 * self.step);
        self.y += self.step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;
    use NavButton as B;

    #[test]
    fn configuration_arrows_change_only_values_at_depth_two() {
        let mut menu = state();
        let style = Style::Intro;
        menu.navigate(style, B::CANCEL, 4);
        assert_eq!(menu.selected, 3);
        menu.navigate(style, B::LEFT, 4);
        assert_eq!(menu.selected, 2);
        menu.enter(8);
        menu.navigate(style, B::RIGHT, 8);
        menu.enter(6);
        assert_eq!(menu.navigate(style, B::LEFT, 6), Action::Decrease);
        assert_eq!(menu.navigate(style, B::RIGHT, 6), Action::Activate);
        assert_eq!(menu.selected, 0);
        menu.navigate(style, B::CANCEL, 6);
        assert_eq!(menu.selected, 1);
        menu.navigate(style, B::CANCEL, 8);
        assert_eq!(menu.selected, 2);
        assert!(menu.open);
    }

    #[test]
    fn path_and_practice_actions() {
        let mut menu = state();
        let style = Style::Paths;
        menu.navigate(style, B::MOREDOWN, 10);
        menu.navigate(style, B::RIGHT, 10);
        assert_eq!(menu.selected, 1);
        assert_eq!(menu.navigate(style, B::START, 10), Action::Activate);
        assert_eq!(menu.navigate(style, B::CANCEL, 10), Action::ReturnHome);
        assert_eq!(practice_action(B::START), Action::ReturnHome);
        assert_eq!(practice_action(B::CANCEL), Action::ReturnHome);
        assert_eq!(practice_action(B::PAUSE), Action::Pause);
        assert_eq!(practice_action(B::UP), Action::Idle);
    }

    #[test]
    fn reset_and_save_require_a_platform_shortcut_in_settings() {
        let ctrl = 0xc0;
        let game = crate::game::desktop();
        let key = |style, depth, code, mods, mask| {
            let press = game.screen_input(0x300, code, mods, mask, &[]);
            settings_key(style, depth, &press)
        };
        let gui = 0xc00;
        assert_eq!(key(Style::Intro, 0, 21, 64, ctrl).action, Shortcut::Ignore);
        assert_eq!(key(Style::Intro, 1, 21, 64, ctrl).action, Shortcut::Reset);
        assert_eq!(key(Style::Paths, 0, 22, 64, gui).action, Shortcut::Ignore);
        let cmd = key(Style::Paths, 0, 22, 0x900, gui);
        assert_eq!(cmd.action, Shortcut::Save);
        assert!(cmd.system);
    }

    #[test]
    fn intro_warning_runs_once_and_server_notice_keeps_its_phase() {
        WALL.set(0);
        let mut screen = intro();
        assert!(screen.start(false));
        assert!(!screen.notice(0));
        screen.target(3, 1);
        WALL.set(100_000_000);
        assert_eq!(screen.selection(), 1.0);
        assert!((screen.depth() - 0.3).abs() < 1e-14);
        assert!(!screen.start(false));
        assert_eq!(screen.depth(), 0.0);
        for second in 1..=10 {
            WALL.set(second * 1_000_000_000);
            assert_eq!(screen.notice(2), second < 5 || second == 10);
        }
        assert_eq!(rotation(10_000), std::f32::consts::PI);
        assert_eq!(rotation(20_000), 0.0);
    }
}

// Keep the selected chart and input devices alive until the last screen
// exits, then release them before shutting down the audio streams.
#[cfg_attr(any(feature = "native-tests", test), derive(Default))]
pub struct Performance {
    pub(crate) playing: crate::playlist::NowPlaying,
    pub(crate) controllers: crate::input::ControllerState,
    pub(crate) audio: crate::devices::Session,
}

#[cfg(feature = "native-tests")]
fn idle_performance() -> Box<Performance> {
    Box::default()
}

impl Performance {
    pub(crate) fn audio(&self) -> &crate::devices::Session {
        &self.audio
    }

    pub(crate) fn playing(&mut self) -> &mut crate::playlist::NowPlaying {
        &mut self.playing
    }
}

pub(crate) struct SongEdit<'a> {
    pub painter: &'a ffi::Painter,
    pub chart: &'a mut ffi::Chart,
    pub audio: &'a ffi::Session,
    pub store: &'a mut ffi::Store,
    pub banners: &'a ffi::Banners,
    pub locale: &'a ffi::ChartText,
}

pub(crate) struct PanelFrame<'a> {
    pub host: ffi::PanelHost<'a>,
    pub painter: &'a ffi::Painter,
    pub window: crate::graph::DrawGuard<'a>,
    pub backgrounds: &'a mut crate::assets::Backgrounds,
    pub labels: &'a ffi::Labels,
}

pub(crate) struct PanelSetup<'a, 'host> {
    pub host: Pin<&'a mut ffi::PanelHost<'host>>,
    pub painter: &'a ffi::Painter,
    pub discovery: &'a ffi::Discovery,
    pub labels: &'a ffi::Labels,
}

impl native::StageState<'_> {
    fn reborrow(&mut self) -> native::StageState<'_> {
        native::StageState {
            painter: self.painter,
            performance: self.performance,
            locale: self.locale,
            store: self.store,
            queue: self.queue,
            banners: self.banners,
            labels: self.labels,
            desktop: self.desktop,
            version: self.version,
        }
    }
}

impl<'host> ffi::PanelHost<'host> {
    pub(crate) fn panel_setup(self: Pin<&mut Self>) -> PanelSetup<'_, 'host> {
        PanelSetup {
            painter: self.stage.painter,
            discovery: self.discovery,
            labels: self.stage.labels,
            host: self,
        }
    }

    pub(crate) fn panel_frame(self: Pin<&mut Self>) -> PanelFrame<'_> {
        let data = self.get_mut();
        let frame = data.adapter.as_mut().frame_resources();
        PanelFrame {
            painter: data.stage.painter,
            labels: data.stage.labels,
            host: native::PanelHost {
                adapter: frame.adapter,
                stage: data.stage.reborrow(),
                discovery: data.discovery,
            },
            #[cfg(feature = "desktop-sdl")]
            window: frame.system.drawing.borrow_mut(),
            #[cfg(not(feature = "desktop-sdl"))]
            window: frame.window,
            backgrounds: frame.backgrounds,
        }
    }

    pub(crate) fn stage_state(self: Pin<&mut Self>) -> native::StageState<'_> {
        self.get_mut().stage.reborrow()
    }

    pub(crate) fn painter(&self) -> &ffi::Painter {
        self.stage.painter
    }
    pub(crate) fn labels(&self) -> &ffi::Labels {
        self.stage.labels
    }
    pub(crate) fn banners(&self) -> &ffi::Banners {
        self.stage.banners
    }
    pub(crate) fn views(&self) -> &crate::game::Desktop {
        self.stage.desktop
    }
    pub(crate) fn queue(&self) -> &crate::playlist::Queue {
        self.stage.queue
    }
    pub(crate) fn performance(&self) -> &Performance {
        self.stage.performance
    }
    pub(crate) fn performance_mut(self: Pin<&mut Self>) -> &mut Performance {
        self.get_mut().stage.performance
    }

    fn ticks(&self) -> u32 {
        self.adapter.ticks()
    }
    #[cfg(feature = "webserver")]
    fn status_text(self: Pin<&mut Self>) -> Result<Vec<u8>, cxx::Exception> {
        self.get_mut().adapter.as_mut().status_text()
    }
    fn catalog(self: Pin<&mut Self>) -> Result<cxx::UniquePtr<native::LocaleHost>, cxx::Exception> {
        self.get_mut().adapter.as_mut().catalog()
    }

    pub(crate) fn audio(&self) -> &ffi::Session {
        self.performance().audio()
    }

    pub(crate) fn audio_mut(self: Pin<&mut Self>) -> &mut ffi::Session {
        &mut self.performance_mut().audio
    }

    pub(crate) fn playing(self: Pin<&mut Self>) -> &mut ffi::NowPlaying {
        self.performance_mut().playing()
    }

    pub(crate) fn song_edit(self: Pin<&mut Self>) -> Result<SongEdit<'_>, cxx::Exception> {
        let state = self.stage_state();
        Ok(SongEdit {
            painter: state.painter,
            chart: native::edit_chart(&mut state.performance.playing)?,
            audio: &state.performance.audio,
            store: state.store,
            banners: state.banners,
            locale: state.locale,
        })
    }

    pub(crate) fn chart(&self) -> Result<&ffi::Chart, &'static str> {
        self.performance().playing.stage_chart()
    }

    pub(crate) fn song_scores(self: Pin<&mut Self>) -> crate::profiles::ffi::SongScores<'_> {
        let state = self.stage_state();
        crate::profiles::ffi::SongScores {
            store: state.store,
            playing: &state.performance.playing,
            text: state.locale.locale(),
        }
    }

    pub(crate) fn save_config(
        mut self: Pin<&mut Self>,
        system: bool,
    ) -> crate::graph::AssetResult<()> {
        let mut catalog = self.as_mut().catalog()?;
        let setup = self.panel_setup();
        setup.painter.settings().store(
            system,
            setup.host.audio_mut(),
            setup.discovery,
            setup.labels,
            catalog.pin_mut(),
        )
    }

    pub(crate) fn progress(
        mut self: Pin<&mut Self>,
        message: &str,
        value: f32,
    ) -> crate::graph::AssetResult<()> {
        self.as_mut().banners().load_message(message, value);
        #[cfg(feature = "desktop-sdl")]
        return self
            .get_mut()
            .adapter
            .as_mut()
            .drawing()
            .render(crate::game::ffi::Layer::Loading);
        #[cfg(not(feature = "desktop-sdl"))]
        Err("Loading screens require an SDL display".into())
    }
}
