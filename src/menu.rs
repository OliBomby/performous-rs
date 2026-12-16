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

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "menus")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/game.rs.h");
        #[namespace = "desktop"]
        type ScreenInput<'a> = crate::game::ffi::ScreenInput<'a>;
        #[namespace = "desktop"]
        type Desktop = crate::game::Desktop;
        #[namespace = "desktop"]
        #[cxx_name = "Layer"]
        type SceneLayer = crate::game::ffi::Layer;
        #[namespace = "desktop"]
        type Banners = crate::game::Banners;
        include!("performous-core/src/input.rs.h");
        #[namespace = "input"]
        type Router = crate::input::Router;
        #[namespace = "input"]
        #[cxx_name = "Action"]
        type Navigation = crate::input::ffi::Action;
        #[namespace = "input"]
        type NavButton = crate::input::ffi::NavButton;
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Menu = crate::settings::ffi::Menu;
        #[namespace = "settings"]
        type Item = crate::settings::ffi::Item;
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
        #[namespace = "settings"]
        type LocaleHost = crate::settings::ffi::LocaleHost;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        include!("performous-core/src/devices.rs.h");
        #[namespace = "devices"]
        type Session = crate::devices::Session;
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
        include!("performous-core/src/graph.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[namespace = ""]
        type Window = crate::graph::ffi::Window;
    }

    // Grading uses the live song. Player entry uses the song retained
    // when the results screen advanced, even if a new song is queued.
    struct StageState<'a> {
        painter: &'a Painter,
        playing: &'a NowPlaying,
        locale: &'a ChartText,
        audio: &'a Session,
        store: &'a mut Store,
        queue: &'a Queue,
        banners: &'a mut Banners,
        labels: &'a Labels,
        desktop: &'a Desktop,
        version: &'a str,
    }

    // Only the loader, mix (missing stem insertion) and note teardown
    // change the active song. Release the borrow before the next callback.
    struct SongEdit<'a> {
        painter: &'a Painter,
        chart: &'a mut Chart,
        audio: &'a Session,
        store: &'a mut Store,
        banners: &'a mut Banners,
        locale: &'a ChartText,
    }

    struct PracticeAccess<'a> {
        desktop: &'a Desktop,
        router: &'a mut Router,
        audio: &'a Session,
    }

    struct PanelSetup<'a> {
        host: Pin<&'a mut PanelHost>,
        painter: &'a Painter,
        discovery: &'a Discovery,
        labels: &'a Labels,
    }
    struct PanelFrame<'a> {
        host: Pin<&'a mut PanelHost>,
        painter: &'a Painter,
        window: Pin<&'a mut Window>,
        backgrounds: &'a mut Backgrounds,
        labels: &'a Labels,
    }
    impl UniquePtr<PanelHost> {}

    // SAFETY: The stateless painter and window, backgrounds, discovery and
    // labels outlive each call and are separate from the panel adapter.
    // PanelHost lends the disjoint desktop, input and audio state
    // only for a practice call. The other panels request fresh settings or
    // device access for each operation. A binding addresses one live item. Its
    // mutable borrow ends before any operation that can reload settings.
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
        type PanelHost;
        fn selection(self: &PanelHost) -> &NowPlaying;
        fn stage_state(self: Pin<&mut PanelHost>) -> StageState<'_>;
        fn song_edit(self: Pin<&mut PanelHost>) -> Result<SongEdit<'_>>;
        fn painter(self: &PanelHost) -> &Painter;
        fn panel_setup(self: Pin<&mut PanelHost>) -> PanelSetup<'_>;
        fn panel_frame(self: Pin<&mut PanelHost>) -> PanelFrame<'_>;
        fn queue(self: &PanelHost) -> &Queue;
        fn playing(self: Pin<&mut PanelHost>) -> &mut NowPlaying;
        fn views(self: &PanelHost) -> &Desktop;
        fn render(self: Pin<&mut PanelHost>, layer: SceneLayer) -> Result<()>;
        fn audio_mut(self: Pin<&mut PanelHost>) -> &mut Session;
        fn practice_access(self: Pin<&mut PanelHost>) -> PracticeAccess<'_>;
        fn banners(self: Pin<&mut PanelHost>) -> &mut Banners;
        fn audio(self: &PanelHost) -> &Session;
        fn ticks(self: &PanelHost) -> u32;
        #[cfg(feature = "webserver")]
        fn status_text(self: Pin<&mut PanelHost>) -> Result<Vec<u8>>;
        fn labels(self: &PanelHost) -> &Labels;
        fn catalog(self: Pin<&mut PanelHost>) -> Result<UniquePtr<LocaleHost>>;
        fn reset_shaders(self: Pin<&mut PanelHost>) -> Result<()>;
    }

    #[derive(Clone, Debug, Default)]
    struct Caption {
        name: String,
        comment: String,
    }
    impl Vec<Caption> {}
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum ItemKind {
        Group,
        Screen,
        Setting,
    }
    #[derive(Debug)]
    struct IntroItem {
        caption: Caption,
        kind: ItemKind,
        image: usize,
        binding: usize,
        screen: String,
        enabled: bool,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum IntroAction {
        Idle,
        Pause,
        Enter,
        Activate,
        Change,
        Quit,
    }
    #[derive(Debug)]
    struct IntroCommand {
        action: IntroAction,
        name: String,
        binding: usize,
        direction: i32,
    }

    #[derive(Debug, PartialEq, Eq)]
    enum Action {
        Idle,
        Activate,
        Decrease,
        Pause,
        ReturnHome,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Shortcut {
        Ignore,
        Save,
        Reset,
    }
    #[derive(Debug)]
    struct SettingsKey {
        action: Shortcut,
        system: bool,
    }
    #[derive(Debug)]
    struct State {
        open: bool,
        parents: Vec<u32>,
        selected: u32,
    }
    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Style {
        Intro,
        Playlist,
        Paths,
        Audio,
    }
    #[derive(Copy, Clone, Default, Debug)]
    struct Row {
        index: usize,
        selected: bool,
        y: f32,
    }
    #[derive(Default, Debug)]
    struct Layout {
        rows: [Row; 13],
        count: usize,
        x: f32,
        margin: f32,
        alpha: f32,
        highlight: f32,
        value_y: f32,
    }

    struct Overlay {
        x: f32,
        y: f32,
        step: f32,
        height: f32,
        next_width: f32,
    }

    extern "Rust" {
        fn navigate(self: &mut State, style: Style, button: NavButton, count: usize) -> Action;
        fn state() -> State;
        fn reset(self: &mut State);
        fn step(self: &mut State, direction: i32, count: usize);
        fn select(self: &mut State, index: u32, count: usize);
        fn last(self: &mut State, count: usize);
        fn enter(self: &mut State, children: usize);
        fn back(self: &mut State);
        fn layout(
            self: &State,
            style: Style,
            count: usize,
            show_value: bool,
            depth_animation: f64,
            selection_animation: f64,
        ) -> Layout;
    }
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

impl ffi::PanelHost {
    pub(crate) fn chart(&self) -> Result<&ffi::Chart, &'static str> {
        self.selection().stage_chart()
    }

    pub(crate) fn song_scores(
        self: std::pin::Pin<&mut Self>,
    ) -> crate::profiles::ffi::SongScores<'_> {
        let state = self.stage_state();
        crate::profiles::ffi::SongScores {
            store: state.store,
            playing: state.playing,
            text: state.locale.locale(),
        }
    }

    pub(crate) fn save_config(
        mut self: std::pin::Pin<&mut Self>,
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
        mut self: std::pin::Pin<&mut Self>,
        message: &str,
        value: f32,
    ) -> Result<(), cxx::Exception> {
        self.as_mut().banners().load_message(message, value);
        self.render(crate::game::ffi::Layer::Loading)
    }
}
