//! Controller priority and transitions for the song picker and jukebox.
use super::ffi::{Action, Command, Context, Shortcut};
use super::ffi::{ScreenInput, SongAccess};
use super::{Browser, Screen};
use crate::input::ffi::{NavButton, NavMenu};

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
        self.timers.idle.value.set(0.0);
        let idle = command(Action::Idle, 0);
        if button == NavButton::PAUSE {
            return command(Action::Pause, 0);
        }
        if matches!(axis, NavMenu::A_PREV | NavMenu::A_NEXT) {
            let dir = if axis == NavMenu::A_PREV { -1 } else { 1 };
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
            NavButton::HOME => return command(Action::Select, 0),
            NavButton::END => return command(Action::Select, -1),
            NavButton::MOREUP => return command(Action::Advance, -10),
            NavButton::MOREDOWN => return command(Action::Advance, 10),
            _ => (),
        }
        if self.jukebox {
            return match (button, axis) {
                (NavButton::CANCEL, _) => {
                    self.jukebox = false;
                    idle
                }
                (NavButton::START, _) => command(Action::Play, 0),
                (_, NavMenu::B_NEXT) => command(Action::Seek, -5),
                (_, NavMenu::B_PREV) => command(Action::Seek, 5),
                _ => idle,
            };
        }
        if button == NavButton::CANCEL {
            if self.menu != 1 {
                self.menu = 1;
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
        if button == NavButton::START {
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
                    self.menu = 1;
                    self.jukebox = true;
                    idle
                }
                _ => idle,
            };
        }
        if matches!(axis, NavMenu::B_PREV | NavMenu::B_NEXT) {
            let dir = if axis == NavMenu::B_PREV { -1 } else { 1 };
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
    pub fn key_action(&mut self, event: &ScreenInput<'_>) -> Shortcut {
        if event.typed {
            self.edit(event.text);
            Shortcut::Search
        } else if event.pressed {
            self.shortcut(event.code, event.modified)
        } else {
            Shortcut::Ignore
        }
    }

    pub fn shortcut(&mut self, scancode: u32, modifier: bool) -> Shortcut {
        match scancode {
            61 => {
                self.jukebox = !self.jukebox;
                Shortcut::Ignore
            }
            42 => {
                self.search.pop();
                Shortcut::Backspace
            }
            _ if self.jukebox => Shortcut::Ignore,
            21 if modifier => Shortcut::Reload,
            43 => Shortcut::Sort,
            62 => Shortcut::Vocals,
            63 => Shortcut::Band,
            64 => Shortcut::FullBand,
            65 => Shortcut::Dance,
            _ => Shortcut::Ignore,
        }
    }
}

impl Browser {
    pub fn search(&mut self, access: &SongAccess<'_>, query: &str) -> Result<(), String> {
        if self.set_filter(query) {
            self.refresh(access)?;
        }
        Ok(())
    }

    pub fn filter_kind(&mut self, access: &SongAccess<'_>, direction: i32) -> Result<(), String> {
        self.change_kind(direction);
        self.refresh(access)
    }

    fn reorder(&mut self, access: &SongAccess<'_>, descending: bool) -> Result<(), String> {
        // Expose the new setting before sorting, even if a sort key fails.
        access
            .text()
            .settings()
            .setting("songs/sort-order")
            .edit()
            .set_count(self.order.get())?;
        self.sort_view(access, descending)
    }

    pub fn sort_specific(
        &mut self,
        access: &SongAccess<'_>,
        order: u16,
        descending: bool,
    ) -> Result<(), String> {
        self.set_order(order);
        self.reorder(access, descending)
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn press_generic(
        &mut self,
        picker: &mut Screen,
        access: &SongAccess<'_>,
        button: &str,
        playlist_empty: bool,
    ) -> Result<Command, String> {
        let (nav, axis) = crate::input::generic_press(button).ok_or("Unknown generic button")?;
        self.control(picker, access, nav, axis, playlist_empty)
    }

    /// Apply list operations against the same snapshot used for the menu
    /// decision. Apply audio and queue changes after releasing the view.
    pub fn control(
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
                self.change_order(cmd.amount);
                self.reorder(access, false)?;
                return Ok(cmd);
            }
            Action::Filter => self.filter_kind(access, cmd.amount)?,
            Action::ClearSearch => self.search(access, picker.search())?,
            _ => return Ok(cmd),
        }
        Ok(command(Action::Idle, 0))
    }

    /// Returns true if the screen must write the updated sort order.
    pub fn key_input(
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
                self.change_order(1);
                self.reorder(access, false)?;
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
