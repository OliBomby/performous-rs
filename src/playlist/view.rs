//! Popups keep the selected queue entry across refreshes of the displayed list.
use super::{Action, Choice, Effect, Snapshot, Viewer};
use crate::{
    animation::Animation,
    input::types::{NavButton, NavMenu},
    menu::{
        self,
        types::{Layout, State, Style},
    },
};

pub struct List {
    viewer: Viewer,
    timer: Animation,
    titles: Vec<String>,
    list: State,
    choices: Vec<Choice>,
    pub(super) captions: Vec<crate::menu::types::Caption>,
    popup: State,
    displayed: Snapshot,
    target: Option<u64>,
}

pub fn list() -> Box<List> {
    Box::new(List {
        viewer: Viewer::default(),
        timer: Animation::new(0.0, 1.0),
        titles: Vec::new(),
        list: menu::state(),
        choices: Vec::with_capacity(5),
        captions: Vec::with_capacity(5),
        popup: menu::state(),
        displayed: Snapshot::default(),
        target: None,
    })
}

impl List {
    pub fn enter(&mut self, timeout: u32, autoplay: bool, empty: bool) -> bool {
        self.viewer = Viewer::default();
        self.timer.restart(f64::from(timeout));
        self.clear();
        empty && !autoplay
    }

    pub fn clear(&mut self) {
        self.captions.clear();
        self.titles.clear();
        self.displayed = Snapshot::default();
        self.target = None;
        self.list.reset();
        self.choices.clear();
        self.popup.reset();
    }

    pub fn expired(&self) -> bool {
        self.viewer.timed_out(self.timer.get())
    }

    /// The final title is the general playlist settings entry.
    pub fn rebuild(&mut self, titles: Vec<String>, songs: Snapshot) {
        self.displayed = songs;
        self.titles = titles;
        self.list.reset();
        if !self.choices.is_empty()
            && let Some(target) = self.target
            && let Some(index) = self
                .displayed
                .items()
                .iter()
                .position(|row| row.id == target)
        {
            self.list.select(index as u32, self.titles.len());
        }
    }

    /// Incoming requests can reorder the list while the host is navigating it.
    /// A popup already has its own target. Otherwise follow the highlighted
    /// request, falling back to the nearest song if it was removed.
    pub(super) fn remote_edit(&mut self, titles: Vec<String>, songs: Snapshot) {
        let index = self.list.selected as usize;
        let selection = self.displayed.items().get(index).map(|row| row.id);
        self.rebuild(titles, songs);
        if self.choices.is_empty() {
            let entries = self.displayed.items();
            let next = match selection {
                None => entries.len(), // View more options
                Some(id) => entries
                    .iter()
                    .position(|row| row.id == id)
                    .unwrap_or_else(|| index.min(entries.len().saturating_sub(1))),
            };
            self.list.select(next as u32, self.titles.len());
        }
    }

    pub(super) fn displayed(&self) -> &Snapshot {
        &self.displayed
    }

    pub fn titles(&self) -> &[String] {
        &self.titles
    }
    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }
    pub fn selected(&self) -> u32 {
        if self.choices.is_empty() {
            self.list.selected
        } else {
            self.popup.selected
        }
    }

    pub fn layout(&self) -> Layout {
        self.list
            .layout(Style::Playlist, self.titles.len(), false, 0.0, 0.0)
    }

    fn open(&mut self, general: bool) {
        self.popup.reset();
        self.choices.clear();
        let index = self.list.selected as usize;
        let entries = self.displayed.items();
        self.target = if general {
            None
        } else {
            entries.get(index).map(|row| row.id)
        };
        if self.target.is_none() {
            self.choices.extend([
                Choice::Continue,
                Choice::Add,
                Choice::Shuffle,
                Choice::Clear,
            ]);
        } else {
            self.choices.push(if index == 0 {
                Choice::Start
            } else {
                Choice::PlayFirst
            });
            self.choices.push(Choice::Remove);
            if index > 0 {
                self.choices.push(Choice::MoveUp);
            }
            if index + 1 < entries.len() {
                self.choices.push(Choice::MoveDown);
            }
        }
        self.choices.push(Choice::Back);
    }

    fn activate(&mut self) -> Effect {
        let choice = self.choices[self.popup.selected as usize];
        self.choices.clear();
        match choice {
            Choice::Continue => Effect::PlayNext,
            Choice::Add => Effect::Browse,
            Choice::Shuffle => Effect::Shuffle,
            Choice::Clear => Effect::Clear,
            Choice::Start | Choice::PlayFirst => self.target.map_or(Effect::Idle, Effect::Play),
            Choice::Remove => self.target.map_or(Effect::Idle, Effect::Remove),
            Choice::MoveUp => self.target.map_or(Effect::Idle, Effect::MoveUp),
            Choice::MoveDown => self.target.map_or(Effect::Idle, Effect::MoveDown),
            Choice::Back => Effect::Idle,
        }
    }

    pub fn navigate(&mut self, button: NavButton, axis: NavMenu) -> Effect {
        let overlay = !self.choices.is_empty();
        let action = self.viewer.handle(button, axis, overlay);
        let mut effect = Effect::Idle;
        match action {
            Action::Pause => effect = Effect::Pause,
            Action::Close => self.choices.clear(),
            Action::Activate if overlay => return self.activate(),
            Action::Options | Action::Activate => {
                self.open(action == Action::Options);
                effect = Effect::Show;
            }
            Action::Previous | Action::Next => {
                let delta = if action == Action::Previous { -1 } else { 1 };
                if overlay {
                    self.popup.step(delta, self.choices.len());
                } else {
                    self.list.step(delta, self.titles.len());
                }
            }
            Action::Idle => (),
        }
        effect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;
    #[test]
    fn auto_advance_restarts_on_entry_and_input_cancels_it() {
        WALL.set(0);
        let mut view = list();
        assert!(!view.enter(2, false, false));
        WALL.set(1_999_999_999);
        assert!(!view.expired());
        WALL.set(2_000_000_000);
        assert!(view.expired());
        view.navigate(NavButton::None, NavMenu::None);
        assert!(!view.expired());
        WALL.set(10_000_000_000);
        assert!(view.enter(1, false, true));
        assert!(!view.expired());
        assert!(!view.enter(1, true, true));
        assert!(!view.expired());
        WALL.set(11_000_000_000);
        assert!(view.expired());
    }
}
