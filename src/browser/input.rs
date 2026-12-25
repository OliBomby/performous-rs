//! Controller priority and transitions for the song picker and jukebox.
use super::types::{Action, Command, Context, Order, Shortcut};
use super::types::{ScreenInput, SongAccess};
use super::{Browser, Screen};
use crate::input::types::{NavButton, NavMenu};
use sdl2::keyboard::Scancode;

fn command(action: Action, amount: i32) -> Command {
    Command { action, amount }
}

// The order matches the translated titles in Labels::playlist.
const PLAYLIST: [Action; 5] = [
    Action::PlayQueue,
    Action::Shuffle,
    Action::ViewQueue,
    Action::ClearQueue,
    Action::Back,
];

impl Screen {
    pub fn handle(&mut self, button: NavButton, axis: NavMenu, context: Context) -> Command {
        self.timers.idle.restart(0.0);
        let idle = command(Action::Idle, 0);
        if button == NavButton::Pause {
            return command(Action::Pause, 0);
        }
        if matches!(axis, NavMenu::APrev | NavMenu::ANext) {
            let dir = if axis == NavMenu::APrev { -1 } else { 1 };
            if let Some(popup) = &mut self.popup {
                popup.step(dir, PLAYLIST.len());
                return idle;
            }
            return match self.menu {
                1 => command(Action::Advance, dir),
                2 => command(Action::Sort, dir),
                3 => command(Action::Filter, dir),
                4 => {
                    self.info = (self.info + dir).rem_euclid(5);
                    idle
                }
                _ => idle,
            };
        }
        // These shortcuts precede jukebox controls in the original handler.
        match button {
            NavButton::Home => return command(Action::Select, 0),
            NavButton::End => return command(Action::Select, -1),
            NavButton::MoreUp => return command(Action::Advance, -10),
            NavButton::MoreDown => return command(Action::Advance, 10),
            _ => (),
        }
        if self.jukebox {
            return match (button, axis) {
                (NavButton::Cancel, _) => {
                    self.jukebox = false;
                    idle
                }
                (NavButton::Start, _) => command(Action::Play, 0),
                (_, NavMenu::BNext) => command(Action::Seek, -5),
                (_, NavMenu::BPrev) => command(Action::Seek, 5),
                _ => idle,
            };
        }
        if button == NavButton::Cancel {
            if self.popup_open() || self.menu != 1 {
                self.close_menu();
                return idle;
            }
            if !self.search.is_empty() {
                self.search.clear();
                return command(Action::ClearSearch, 0);
            }
            if context.filtered {
                return command(Action::Filter, 0);
            }
            return command(Action::Intro, 0);
        }
        if context.empty {
            return idle;
        }
        if button == NavButton::Start {
            if let Some(popup) = self.popup.take() {
                let action = PLAYLIST[popup.selected as usize];
                // View activates another screen. Its return resets the picker.
                if action != Action::ViewQueue {
                    self.menu = 1;
                }
                return command(action, popup.selected as i32);
            }
            return match self.menu {
                0 if context.playlist_empty => {
                    self.menu = 1;
                    command(Action::Queue, 0)
                }
                0 => {
                    self.popup = Some(crate::menu::state());
                    idle
                }
                1 => command(Action::Play, 0),
                4 => {
                    self.enter_jukebox();
                    idle
                }
                _ => idle,
            };
        }
        if matches!(axis, NavMenu::BPrev | NavMenu::BNext) {
            let dir = if axis == NavMenu::BPrev { -1 } else { 1 };
            if let Some(popup) = &mut self.popup {
                popup.step(dir, PLAYLIST.len());
                return idle;
            }
            self.menu = (self.menu as i32 - dir).clamp(0, 4) as u32;
        }
        idle
    }
}

impl Screen {
    pub(crate) fn key_action(&mut self, event: &ScreenInput<'_>) -> Shortcut {
        if event.typed {
            self.edit(event.text);
            Shortcut::Search
        } else if event.pressed
            && event.code == Scancode::B as u32
            && event.modified
            && event.shift
            && !event.repeat
            && !self.jukebox
            && !self.popup_open()
        {
            Shortcut::GenerateOffVocal
        } else if event.pressed {
            self.shortcut(event.code, event.modified)
        } else {
            Shortcut::Ignore
        }
    }

    pub fn shortcut(&mut self, scancode: u32, modifier: bool) -> Shortcut {
        let Some(key) = Scancode::from_i32(scancode as i32) else {
            return Shortcut::Ignore;
        };
        match key {
            Scancode::F4 => {
                if self.jukebox {
                    self.leave_jukebox();
                } else {
                    self.enter_jukebox();
                }
                Shortcut::Ignore
            }
            Scancode::Backspace => {
                self.search.pop();
                Shortcut::Backspace
            }
            _ if self.jukebox => Shortcut::Ignore,
            Scancode::R if modifier => Shortcut::Reload,
            Scancode::Tab => Shortcut::Sort,
            Scancode::F5 => Shortcut::Vocals,
            Scancode::F6 => Shortcut::Band,
            Scancode::F7 => Shortcut::FullBand,
            Scancode::F8 => Shortcut::Dance,
            _ => Shortcut::Ignore,
        }
    }
}

impl Browser {
    pub(crate) fn search(&mut self, access: &SongAccess<'_>, query: &str) -> Result<(), String> {
        if self.set_filter(query) {
            self.refresh(access)?;
        } else if matches!(self.order(), Order::Score | Order::MostSung) {
            // Re-entering the picker reapplies the same search. A new score
            // or difficulty can change the ranking without a library scan.
            self.sort_view(access)?;
        }
        Ok(())
    }

    fn filter_kind(&mut self, access: &SongAccess<'_>, direction: i32) -> Result<(), String> {
        self.change_kind(direction);
        self.refresh(access)
    }

    fn reorder(&mut self, access: &SongAccess<'_>, direction: i32) -> Result<(), String> {
        self.change_order(direction);
        // Expose the new setting before sorting, even if a sort key fails.
        access
            .charts
            .settings()
            .setting("songs/sort-order")
            .edit()
            .set_count(self.order as u16)?;
        self.sort_view(access)
    }

    /// Apply list operations against the same snapshot used for the menu
    /// decision. Apply audio and queue changes after releasing the view.
    pub(crate) fn control(
        &mut self,
        picker: &mut Screen,
        access: &SongAccess<'_>,
        button: NavButton,
        axis: NavMenu,
        playlist_empty: bool,
    ) -> Result<Command, String> {
        let cmd = picker.handle(
            button,
            axis,
            Context {
                empty: self.visible.is_empty(),
                filtered: self.kind() != 0,
                playlist_empty,
            },
        );
        match cmd.action {
            Action::Select | Action::Advance => {
                self.navigate(cmd.amount, cmd.action == Action::Advance)
            }
            Action::Sort => {
                self.reorder(access, cmd.amount)?;
                return Ok(cmd);
            }
            Action::Filter => self.filter_kind(access, cmd.amount)?,
            Action::ClearSearch => self.search(access, picker.search())?,
            _ => return Ok(cmd),
        }
        Ok(command(Action::Idle, 0))
    }

    /// Returns true if the screen must write the updated sort order.
    pub(crate) fn key_input(
        &mut self,
        picker: &mut Screen,
        access: &SongAccess<'_>,
        shortcut: Shortcut,
    ) -> Result<bool, String> {
        let mut save = false;
        match shortcut {
            Shortcut::Backspace | Shortcut::Reload | Shortcut::Search => {
                self.search(access, picker.search())?;
            }
            Shortcut::Sort => {
                self.reorder(access, 1)?;
                save = true;
            }
            Shortcut::Vocals | Shortcut::Band | Shortcut::FullBand | Shortcut::Dance => {
                self.cycle(match shortcut {
                    Shortcut::Vocals => 2,
                    Shortcut::Band => 3,
                    Shortcut::FullBand => 4,
                    _ => 1,
                });
                self.refresh(access)?;
            }
            _ => (),
        }
        if self.visible.is_empty() {
            picker.leave_jukebox();
        }
        Ok(save)
    }
}

#[test]
fn generate_off_vocal_requires_a_fresh_shortcut_in_the_picker() {
    let desktop = crate::game::desktop();
    let mut picker = super::screen();
    picker.edit(b"song");
    let key = |kind, mods| desktop.screen_input(kind, 5, mods, 0xc0, &[]);
    let mut generate = key(0x300, 0x41);
    assert_eq!(picker.key_action(&generate), Shortcut::GenerateOffVocal);
    assert_eq!(picker.search(), "song");
    assert_eq!(picker.key_action(&key(0x300, 0x40)), Shortcut::Ignore);
    assert_eq!(picker.key_action(&key(0x300, 1)), Shortcut::Ignore);
    assert_eq!(picker.key_action(&key(0x301, 0x41)), Shortcut::Ignore);
    generate.repeat = true;
    assert_eq!(picker.key_action(&generate), Shortcut::Ignore);
    generate.repeat = false;
    picker.enter_jukebox();
    assert_eq!(picker.key_action(&generate), Shortcut::Ignore);
}

#[test]
fn reload_keeps_the_search_and_ignores_releases_and_jukebox_shortcuts() {
    let desktop = crate::game::desktop();
    let mut picker = super::screen();
    let mut key = |kind, code, mods, text: &[u8]| {
        picker.key_action(&desktop.screen_input(kind, code, mods, 0xc0, text))
    };
    assert_eq!(key(0x303, 0, 0, "Café".as_bytes()), Shortcut::Search);
    assert_eq!(key(0x300, 21, 0x40, b""), Shortcut::Reload);
    assert_eq!(key(0x301, 21, 0x40, b""), Shortcut::Ignore);
    assert_eq!(key(0x300, 61, 0, b""), Shortcut::Ignore);
    assert_eq!(key(0x300, 21, 0x40, b""), Shortcut::Ignore);
    assert_eq!(key(0x300, 42, 0, b""), Shortcut::Backspace);
    assert_eq!(picker.search(), "Caf");
}
