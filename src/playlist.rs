//! Queue operations from the song browser, playlist menu and web server.
//! Frames keep a shared snapshot until all titles and covers have been drawn.

mod art;
pub use art::{Art, art};
mod cache;
mod fair;
mod queue;
pub use queue::{Entry, Queue, Snapshot};
pub(crate) use queue::{NowPlaying, PlayMode};
mod screen;
mod view;
pub use view::{List, list};

use crate::input::types::{NavButton, NavMenu};
use crate::library::Song;
use crate::menu::types::{Caption, Layout};

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Action {
    Idle,
    Close,
    Options,
    Pause,
    Activate,
    Previous,
    Next,
}
#[derive(Default)]
pub struct Viewer {
    interrupted: bool,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Choice {
    Continue,
    Add,
    Shuffle,
    Clear,
    Start,
    PlayFirst,
    Remove,
    MoveUp,
    MoveDown,
    Back,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Idle,
    Show,
    Pause,
    Browse,
    Shuffle,
    PlayNext,
    Play(Song),
    Rebuild,
}

pub struct Selection {
    pub update: Update,
    pub changed: bool,
}
#[derive(Default)]
pub struct Schedule {
    tentative: bool,
    seconds: f64,
}
#[derive(Default)]
pub struct Covers {
    pub x: [f32; 9],
    pub count: usize,
}

struct MenuFrame<'a> {
    layout: Layout,
    titles: &'a [String],
    captions: &'a [Caption],
    selected: usize,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Effect {
    Idle,
    Show,
    Pause,
    Browse,
    Shuffle,
    Clear,
    PlayNext,
    Play(u64),
    Remove(u64),
    MoveUp(u64),
    MoveDown(u64),
}

impl Viewer {
    pub fn handle(&mut self, button: NavButton, axis: NavMenu, overlay: bool) -> Action {
        // Every navigation event cancels auto-advance, even an unmapped button.
        self.interrupted = true;
        match button {
            NavButton::Cancel if overlay => Action::Close,
            NavButton::Cancel => Action::Options,
            NavButton::Pause => Action::Pause,
            NavButton::Start => Action::Activate,
            _ if matches!(axis, NavMenu::APrev | NavMenu::BPrev) => Action::Previous,
            _ if matches!(axis, NavMenu::ANext | NavMenu::BNext) => Action::Next,
            _ => Action::Idle,
        }
    }

    pub fn timed_out(&self, remaining: f64) -> bool {
        !self.interrupted && remaining == 0.0
    }
}

impl Schedule {
    pub fn caption(
        &mut self,
        number: u32,
        artist: &str,
        title: &str,
        duration: f64,
        timeout: u32,
    ) -> String {
        let start = self.seconds as u64;
        if duration.is_finite() && duration > 0. {
            self.seconds += duration;
        }
        self.seconds += f64::from(timeout);
        let marker = if self.tentative { "~" } else { "" };
        let hours = start / 3600;
        let minutes = start / 60 % 60;
        let seconds = start % 60;
        if hours == 0 {
            format!("#{number}: {artist} - {title} {marker}{minutes:02}:{seconds:02}")
        } else {
            format!("#{number}: {artist} - {title} {marker}{hours}:{minutes:02}:{seconds:02}")
        }
    }
}

pub fn covers(length: usize) -> Covers {
    let mut result = Covers::default();
    result.count = length.min(result.x.len());
    for (i, x) in result.x[..result.count].iter_mut().enumerate() {
        *x = -0.4 + 0.9 * (i as f32 / 9.0);
    }
    result
}

impl Covers {
    fn layers(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.x[..self.count].iter().copied().enumerate().rev()
    }
}
