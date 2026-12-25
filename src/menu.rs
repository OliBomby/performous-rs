//! Menu navigation and the scrolling lists in the intro, path picker and playlist.
//! A submenu is addressed by its path from the root, never by a pointer into
//! the host's resizable vector of translated options.
mod folders;
mod screens;
pub(crate) use folders::folder_picker;
pub(crate) use screens::View;
mod intro;
mod paint;
mod popup;
pub use popup::Popup;
mod preferences;
use preferences::paths_key;

mod model;

pub mod types {
    pub use super::model::*;
    pub(crate) use crate::{game::Banners, graph::types::Painter, settings::types::Labels};

    /// A single screen action borrows the session. Release chart and
    /// drawing guards before calling another screen.
    pub(crate) struct PanelHost<'a> {
        pub(crate) performance: &'a mut super::Performance,
        pub(crate) library: &'a mut crate::browser::Library,
        pub(crate) queue: &'a crate::playlist::Queue,
        pub(crate) banners: &'a Banners,
        pub(crate) desktop: &'a crate::game::Desktop,
        pub(crate) version: &'a str,
        pub(crate) discovery: &'a crate::devices::types::Discovery,
        pub(crate) system: &'a crate::sdl::System,
        pub(crate) art: &'a mut crate::game::BannerArt,
    }

    pub(crate) use crate::game::types::ScreenInput;
    pub(crate) use crate::graph::DrawState;
    pub(crate) use crate::input::types::{Action as Navigation, NavButton};
    pub(crate) use crate::settings::types::Item;
}

use crate::{animation::Animation, input::types::NavButton};
use types::{Action, Layout, Row, ScreenInput, SettingsKey, Shortcut, State, Style};

pub struct Intro {
    theme: Option<Box<crate::graph::IntroTheme>>,
    nav: State,
    pages: Vec<Vec<types::IntroItem>>,
    first: bool,
    selection: Animation,
    depth: Animation,
    width: f32,
}

pub fn intro() -> Box<Intro> {
    Box::new(Intro {
        theme: None,
        nav: state(),
        pages: Vec::new(),
        first: true,
        selection: Animation::new(0.0, 10.0),
        depth: Animation::new(0.0, 3.0),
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
        self.selection.set_target(f64::from(selection));
        self.depth.set_target(f64::from(depth));
    }

    pub fn selection(&self) -> f64 {
        self.selection.get()
    }
    pub fn depth(&self) -> f64 {
        self.depth.get()
    }

    pub fn notice(&self, access: u32) -> bool {
        matches!(access, 1 | 2)
    }
}

pub fn rotation(ticks: u32) -> f32 {
    let fraction = (f64::from(ticks % 20000) / 20000.0) as f32;
    (std::f64::consts::TAU * f64::from(fraction)) as f32
}

pub(crate) fn practice_action(button: NavButton) -> Action {
    match button {
        NavButton::Cancel | NavButton::Start => Action::ReturnHome,
        NavButton::Pause => Action::Pause,
        _ => Action::Idle,
    }
}

pub fn settings_key(style: Style, depth: u32, event: &ScreenInput<'_>) -> SettingsKey {
    use sdl2::keyboard::Scancode;
    let enabled = matches!(style, Style::Paths | Style::Audio) || (style == Style::Intro && depth > 0);
    let action = match Scancode::from_i32(event.code as i32) {
        _ if !enabled || !event.modified => Shortcut::Ignore,
        Some(Scancode::R) => Shortcut::Reset,
        Some(Scancode::S) if style != Style::Audio => Shortcut::Save,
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
            B::Cancel if !intro => return Action::ReturnHome,
            B::Cancel if self.parents.is_empty() => self.last(count),
            B::Cancel => self.back(),
            B::Pause => return Action::Pause,
            B::Start => return Action::Activate,
            B::Left if editing => return Action::Decrease,
            B::Right if editing => return Action::Activate,
            B::Left if intro => self.step(-1, count),
            B::Right if intro => self.step(1, count),
            // Menu::move only used the sign, even for the folder picker's +/-5.
            B::Up | B::MoreUp => self.step(-1, count),
            B::Down | B::MoreDown => self.step(1, count),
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
            Style::Playlist => (7, -0.44, 0.04, -0.15_f32, 0.05, 0.049),
            Style::Paths => (13, -0.45, 0.04, -0.15, 0.03, 0.03),
            _ => (5, -0.35, 0.03, -0.1, 0.065, 0.065),
        };
        let depth = self.parents.len();
        let selected = self.selected as usize;
        // Level two reserves an extra line for the current config value.
        // A list exactly as long as the viewport always starts at zero.
        let first = if count > slots {
            selected.saturating_sub(1).min(count - slots + usize::from(depth == 2))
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
            value_y: (-0.1 + (cursor + 1.0) * if style == Style::Playlist { 0.08 } else { 0.065 }) as f32,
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
pub fn overlay(width: f32, text_height: f32, count: usize) -> types::Overlay {
    let step = text_height * 0.85;
    let height = count as f32 * step + step;
    types::Overlay {
        x: -width * 0.5 + step,
        y: -height * 0.5 + step,
        step,
        height,
        next_width: 0.0,
    }
}

impl types::Overlay {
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
        menu.navigate(style, B::Cancel, 4);
        assert_eq!(menu.selected, 3);
        menu.navigate(style, B::Left, 4);
        assert_eq!(menu.selected, 2);
        menu.enter(8);
        menu.navigate(style, B::Right, 8);
        menu.enter(6);
        assert_eq!(menu.navigate(style, B::Left, 6), Action::Decrease);
        assert_eq!(menu.navigate(style, B::Right, 6), Action::Activate);
        assert_eq!(menu.selected, 0);
        menu.navigate(style, B::Cancel, 6);
        assert_eq!(menu.selected, 1);
        menu.navigate(style, B::Cancel, 8);
        assert_eq!(menu.selected, 2);
        assert!(menu.open);
    }

    #[test]
    fn path_and_practice_actions() {
        let mut menu = state();
        let style = Style::Paths;
        menu.navigate(style, B::MoreDown, 10);
        menu.navigate(style, B::Right, 10);
        assert_eq!(menu.selected, 1);
        assert_eq!(menu.navigate(style, B::Start, 10), Action::Activate);
        assert_eq!(menu.navigate(style, B::Cancel, 10), Action::ReturnHome);
        assert_eq!(practice_action(B::Start), Action::ReturnHome);
        assert_eq!(practice_action(B::Cancel), Action::ReturnHome);
        assert_eq!(practice_action(B::Pause), Action::Pause);
        assert_eq!(practice_action(B::Up), Action::Idle);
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
    fn intro_warning_runs_once() {
        WALL.set(0);
        let mut screen = intro();
        assert!(screen.start(false));
        screen.target(3, 1);
        WALL.set(100_000_000);
        assert_eq!(screen.selection(), 1.0);
        assert!((screen.depth() - 0.3).abs() < 1e-14);
        assert!(!screen.start(false));
        assert_eq!(screen.depth(), 0.0);
        assert_eq!(rotation(10_000), std::f32::consts::PI);
        assert_eq!(rotation(20_000), 0.0);
    }

    #[test]
    fn webserver_notice_stays_visible_while_enabled() {
        WALL.set(0);
        let screen = intro();
        for second in 0..=10 {
            WALL.set(second * 1_000_000_000);
            assert!(screen.notice(1), "localhost at {second}s");
            assert!(screen.notice(2), "all connections at {second}s");
            assert!(!screen.notice(0), "disabled at {second}s");
        }
    }
}

// Keep the last performance alive through player entry, even when the
// queue has already selected another song.
#[derive(Default)]
pub(crate) struct Results {
    pub(crate) board: crate::scores::Board,
    pub(crate) singers: crate::playback::Singers,
}

// Keep the selected chart and input devices alive until the last screen
// exits, then release them before shutting down the audio streams.
#[cfg_attr(test, derive(Default))]
pub struct Performance {
    pub(crate) results: Results,
    pub(crate) playing: crate::playlist::NowPlaying,
    pub(crate) controllers: crate::input::ControllerState,
    pub(crate) audio: crate::devices::Session,
}

impl<'host> types::PanelHost<'host> {
    // All draw passes finish before another callback can render. Borrow the
    // display independently of the song, playlist and background chooser.
    pub(crate) fn window(&self) -> crate::graph::AssetResult<crate::graph::DrawGuard<'host>> {
        Ok(self.system.drawing.try_borrow_mut()?)
    }

    #[cfg(feature = "webserver")]
    fn status_text(&self) -> (Vec<u8>, Option<std::sync::Arc<str>>) {
        let mut text = types::Labels.translate(b"Webserver active!\n connect to this computer\nusing: ");
        let notice = self.library.notice.lock().unwrap_or_else(|e| e.into_inner());
        text.extend_from_slice(notice.text.as_bytes());
        (text, notice.url.clone())
    }

    pub(crate) fn chart(&self) -> Result<crate::library::ChartRead<'_>, &'static str> {
        self.performance.playing.stage_chart()
    }

    pub(crate) fn song_scores(&mut self) -> crate::profiles::types::SongScores<'_> {
        crate::profiles::types::SongScores {
            store: self.library.history.get_mut(),
            playing: &self.performance.playing,
            results: &mut self.performance.results,
        }
    }

    pub(crate) fn save_config(&mut self, system: bool) -> crate::graph::AssetResult<()> {
        use crate::logging::{
            record,
            types::{Level, System},
        };
        let settings = self.system.painter.settings();
        settings.store(system, || {
            record(
                System::Audio,
                Level::Info,
                b"Audio backend changed; will now restart audio subsystem.",
            );
            self.performance.audio.restart_audio(self.discovery, settings)?;
            self.performance.audio.menu_music(settings)?;
            Ok(())
        })
    }

    pub(crate) fn progress(&mut self, message: &str, value: f32) -> crate::graph::AssetResult<()> {
        self.banners.load_message(message, value);
        self.render(crate::game::types::Layer::Loading)
    }
}
