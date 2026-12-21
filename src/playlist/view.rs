//! Navigation and countdown for the screen between songs. A remote edit
//! resets the list underneath an open popup, but the popup keeps its index.
use super::{Action, Choice, Command, Effect, Viewer};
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
    song: u32,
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
        song: 0,
    })
}

impl List {
    pub fn enter(&mut self, timeout: u32, autoplay: bool, empty: bool) -> bool {
        self.viewer = Viewer::default();
        self.timer.value.set(f64::from(timeout));
        self.clear();
        empty && !autoplay
    }

    pub fn clear(&mut self) {
        self.captions.clear();
        self.titles.clear();
        self.list.reset();
        self.choices.clear();
        self.popup.reset();
    }

    pub fn expired(&self) -> bool {
        self.viewer.timed_out(self.timer.get())
    }

    /// The final title is the general playlist settings entry.
    pub fn rebuild(&mut self, titles: Vec<String>) {
        self.titles = titles;
        self.list.reset();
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

    fn open(&mut self, general: bool, count: usize) {
        self.popup.reset();
        self.choices.clear();
        if general {
            self.choices.extend([
                Choice::Continue,
                Choice::Add,
                Choice::Shuffle,
                Choice::Clear,
            ]);
        } else {
            self.song = self.list.selected;
            self.choices.push(if self.song == 0 {
                Choice::Start
            } else {
                Choice::PlayFirst
            });
            self.choices.push(Choice::Remove);
            if self.song > 0 {
                self.choices.push(Choice::MoveUp);
            }
            if self.song as usize + 1 < count {
                self.choices.push(Choice::MoveDown);
            }
        }
        self.choices.push(Choice::Back);
    }

    fn activate(&mut self) -> Command {
        let choice = self.choices[self.popup.selected as usize];
        let index = self.song;
        let mut other = index;
        let effect = match choice {
            Choice::Continue => Effect::PlayNext,
            Choice::Add => Effect::Browse,
            Choice::Shuffle => Effect::Shuffle,
            Choice::Clear => Effect::Clear,
            Choice::Start | Choice::PlayFirst => Effect::Play,
            Choice::Remove => Effect::Remove,
            Choice::MoveUp => {
                other -= 1;
                Effect::Swap
            }
            Choice::MoveDown => {
                other += 1;
                Effect::Swap
            }
            Choice::Back => Effect::Idle,
        };
        // A stale play request can fail if a remote client removed the
        // entry. Leave the menu open in that case, as the desktop did.
        if !matches!(effect, Effect::Play | Effect::PlayNext) {
            self.choices.clear();
        }
        Command {
            effect,
            index,
            other,
        }
    }

    pub fn navigate(&mut self, button: NavButton, axis: NavMenu, count: usize) -> Command {
        let overlay = !self.choices.is_empty();
        let action = self.viewer.handle(button, axis, overlay);
        let mut effect = Effect::Idle;
        match action {
            Action::Pause => effect = Effect::Pause,
            Action::Close => self.choices.clear(),
            Action::Activate if overlay => return self.activate(),
            Action::Options | Action::Activate => {
                let general = action == Action::Options
                    || self.list.selected as usize + 1 >= self.titles.len();
                self.open(general, count);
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
        Command {
            effect,
            index: 0,
            other: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;
    #[test]
    fn auto_advance_keeps_the_clock_across_visits_and_input_cancels_it() {
        WALL.set(0);
        let mut view = list();
        assert!(!view.enter(2, false, false));
        WALL.set(3_000_000_000);
        assert!(!view.expired());
        WALL.set(4_000_000_000);
        assert!(view.expired());
        view.navigate(NavButton::NONE, NavMenu::NONE, 0);
        assert!(!view.expired());
        WALL.set(10_000_000_000);
        assert!(view.enter(1, false, true));
        assert!(view.expired());
        assert!(!view.enter(1, true, true));
        assert!(!view.expired());
    }
}
