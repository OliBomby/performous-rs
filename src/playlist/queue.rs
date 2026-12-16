use super::{Effect, List, NavButton, NavMenu, Selection, Update};
use crate::library::{ChartRead, Live as Entry, Song, ffi::Chart};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

/// The selection belongs to the desktop, independent of later queue edits.
/// Keep the original chart for score entry until the next round is graded.
#[derive(Default)]
pub struct NowPlaying {
    stage: Song,
    scores: Song,
}

pub fn now_playing() -> Box<NowPlaying> {
    Box::default()
}

impl NowPlaying {
    #[cfg(feature = "native-tests")]
    pub(super) fn select_copy(&mut self, song: &Song) {
        self.select_song(song.clone());
    }

    pub fn select_song(&mut self, song: Song) {
        self.stage = song;
    }

    pub fn begin_entry(&mut self) {
        self.scores = self.stage.clone();
    }

    pub fn stage_song(&self) -> &Song {
        &self.stage
    }

    pub(crate) fn stage_chart(&self) -> Result<ChartRead<'_>, &'static str> {
        self.stage.read().ok_or("Missing song for gameplay")
    }

    pub(crate) fn edit_stage(
        &mut self,
    ) -> Result<std::sync::RwLockWriteGuard<'_, Chart>, &'static str> {
        self.stage.edit().ok_or("Missing song for gameplay")
    }

    pub(crate) fn score_chart(&self) -> Result<ChartRead<'_>, &'static str> {
        self.scores
            .read()
            .ok_or("Missing song for player selection")
    }

    pub fn score_song(&self) -> &Song {
        &self.scores
    }
}

pub struct Queue {
    state: Mutex<State>,
    edited: AtomicBool,
}

pub struct Snapshot(Arc<Vec<Entry>>);

impl Snapshot {
    pub fn items(&self) -> &[Entry] {
        &self.0
    }
}

struct State {
    songs: Arc<Vec<Entry>>,
    current: Song,
}

pub fn new_queue() -> Box<Queue> {
    Box::new(Queue {
        state: Mutex::new(State {
            songs: Arc::default(),
            current: Song::default(),
        }),
        edited: AtomicBool::new(false),
    })
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn size(&self) -> usize {
        self.lock().songs.len()
    }

    pub fn empty(&self) -> bool {
        self.size() == 0
    }

    /// Keep a stable order across drawing and media lookups without
    /// holding the queue mutex during those operations.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot(Arc::clone(&self.lock().songs))
    }

    pub(super) fn native_snapshot(&self) -> Box<Snapshot> {
        Box::new(self.snapshot())
    }

    pub fn notify_edit(&self) {
        self.edited.store(true, Ordering::Release);
    }

    pub fn take_edit(&self) -> bool {
        self.edited.swap(false, Ordering::AcqRel)
    }

    pub fn dispatch(&self, list: &mut List, button: NavButton, axis: NavMenu) -> Selection {
        self.lock().dispatch(list, button, axis)
    }

    pub(super) fn push_copy(&self, song: &Song) {
        self.push(song.clone());
    }

    pub fn push(&self, song: Song) {
        if !song.is_null() {
            self.lock().edit().push(Entry { song });
        }
    }

    pub fn take(&self, index: usize) -> Song {
        self.lock().take(index)
    }

    pub fn remove(&self, index: usize) -> bool {
        self.lock().remove(index)
    }

    pub fn swap(&self, from: usize, to: usize) {
        self.lock().swap(from, to);
    }

    pub fn move_song(&self, from: usize, to: usize) {
        let mut state = self.lock();
        if from == to || from.max(to) >= state.songs.len() {
            return;
        }
        let range = &mut state.edit()[from.min(to)..=from.max(to)];
        if from < to {
            range.rotate_left(1);
        } else {
            range.rotate_right(1);
        }
    }

    pub fn clear(&self) {
        self.lock().clear();
    }

    pub fn shuffle(&self) -> Result<(), cxx::Exception> {
        crate::platform::shuffle(self.lock().edit())
    }
}

impl State {
    /// Resolve a popup against the current queue under the same lock as
    /// its edit. The popup can still name an entry that has disappeared.
    fn dispatch(&mut self, list: &mut List, button: NavButton, axis: NavMenu) -> Selection {
        let command = list.navigate(button, axis, self.songs.len());
        let index = command.index as usize;
        let mut song = Song::default();
        let mut changed = false;
        let update = match command.effect {
            Effect::Idle => Update::Idle,
            Effect::Pause => Update::Pause,
            Effect::Show => Update::Show,
            Effect::PlayNext => Update::PlayNext,
            Effect::Shuffle => Update::Shuffle,
            Effect::Browse => Update::Browse,
            Effect::Play => {
                song = self.take(index);
                changed = !song.is_null();
                if changed { Update::Play } else { Update::Idle }
            }
            Effect::Swap => {
                self.swap(index, command.other as usize);
                changed = true;
                Update::Rebuild
            }
            Effect::Remove => {
                changed = self.remove(index);
                if self.songs.is_empty() {
                    Update::Browse
                } else {
                    Update::Rebuild
                }
            }
            Effect::Clear => {
                self.clear();
                changed = true;
                Update::Browse
            }
        };
        Selection {
            update,
            changed,
            song,
        }
    }

    // Only copy chart handles if a frame still observes the old order.
    fn edit(&mut self) -> &mut Vec<Entry> {
        Arc::make_mut(&mut self.songs)
    }

    fn clear(&mut self) {
        if let Some(songs) = Arc::get_mut(&mut self.songs) {
            songs.clear();
        } else {
            self.songs = Arc::default();
        }
    }

    fn take(&mut self, index: usize) -> Song {
        if index >= self.songs.len() {
            return Song::default();
        }
        self.current = self.edit().remove(index).song;
        self.current.clone()
    }

    fn remove(&mut self, index: usize) -> bool {
        if index >= self.songs.len() {
            return false;
        }
        self.edit().remove(index);
        true
    }

    fn swap(&mut self, from: usize, to: usize) {
        if from != to && from.max(to) < self.songs.len() {
            self.edit().swap(from, to);
        }
    }
}
