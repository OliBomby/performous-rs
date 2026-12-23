use super::{Effect, List, NavButton, NavMenu, Selection, Update, cache};
use crate::library::{ChartRead, Song, Store, types::Chart};
use std::path::{Path, PathBuf};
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

#[derive(Default)]
pub struct Queue {
    state: Mutex<State>,
    edited: AtomicBool,
    cache: Option<Mutex<PathBuf>>,
}

/// Two requests for the same chart are distinct entries, even after a shuffle.
#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub song: Song,
}

#[derive(Default)]
pub struct Snapshot(Arc<Vec<Entry>>);

impl Snapshot {
    pub fn items(&self) -> &[Entry] {
        &self.0
    }
}

#[derive(Default)]
struct State {
    songs: Arc<Vec<Entry>>,
    next_id: u64,
    pending: Arc<[cache::Filename]>,
    dirty: bool,
}

pub fn new_queue() -> Box<Queue> {
    Box::default()
}

impl Queue {
    pub(crate) fn cached(directory: &Path) -> Self {
        let path = directory.join("Playlist.json");
        Self {
            state: Mutex::new(State {
                pending: cache::load(&path).into(),
                ..State::default()
            }),
            cache: Some(Mutex::new(path)),
            ..Self::default()
        }
    }

    /// The initial scan publishes incrementally. Keep the recovered requests
    /// ahead of any new ones, unless the user cleared the queue in the meantime.
    pub(crate) fn restore(&self, library: &Store) {
        let pending = self.lock().pending.clone();
        if pending.is_empty() {
            return;
        }
        let songs = cache::resolve(&pending, library);
        self.update(|state| {
            if state.pending.is_empty() {
                return;
            }
            state.pending = Arc::default();
            let count = songs.len();
            for song in songs {
                state.push(song);
            }
            state.edit().rotate_right(count);
            if count > 0 {
                self.notify_edit();
            }
        });
    }

    pub(crate) fn discard_cache(&self) {
        if let Some(path) = &self.cache {
            cache::remove(&path.lock().unwrap_or_else(|e| e.into_inner()));
        }
    }

    fn update<T>(&self, edit: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.lock();
        let result = edit(&mut state);
        if std::mem::take(&mut state.dirty)
            && let Some(path) = &self.cache
        {
            drop(state);
            // Serialize desktop and web writes. Snapshot *after* acquiring the
            // writer lock so a delayed writer cannot publish an older order.
            let path = path.lock().unwrap_or_else(|e| e.into_inner());
            let state = self.lock();
            let pending = state.pending.clone();
            let songs = state.songs.clone();
            drop(state);
            cache::save(&path, &pending, &songs);
        }
        result
    }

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

    pub fn notify_edit(&self) {
        self.edited.store(true, Ordering::Release);
    }

    pub fn take_edit(&self) -> bool {
        self.edited.swap(false, Ordering::AcqRel)
    }

    pub fn dispatch(&self, list: &mut List, button: NavButton, axis: NavMenu) -> Selection {
        self.update(|state| state.dispatch(list, button, axis))
    }

    pub fn push(&self, song: Song) {
        if !song.is_null() {
            self.update(|state| state.push(song));
        }
    }

    pub fn take(&self, index: usize) -> Song {
        self.update(|state| state.take(index))
    }

    pub fn remove(&self, index: usize) -> bool {
        self.remove_at(index, None)
    }

    pub fn remove_at(&self, index: usize, expected: Option<u64>) -> bool {
        self.update(|state| state.matches(index, expected) && state.remove(index))
    }

    pub fn swap(&self, from: usize, to: usize) {
        self.update(|state| state.swap(from, to));
    }

    pub fn move_song(&self, from: usize, to: usize) {
        self.move_from(from, to, None);
    }

    pub fn move_from(&self, from: usize, to: usize, expected: Option<u64>) -> bool {
        self.update(|state| state.move_from(from, to, expected))
    }

    pub fn clear(&self) {
        self.update(State::clear);
    }

    pub fn shuffle(&self) {
        self.update(|state| fastrand::shuffle(state.edit()));
    }
}

impl State {
    fn push(&mut self, song: Song) {
        let id = self.next_id;
        self.next_id += 1;
        self.edit().push(Entry { id, song });
    }

    fn move_from(&mut self, from: usize, to: usize, expected: Option<u64>) -> bool {
        if !self.matches(from, expected) || to >= self.songs.len() {
            return false;
        }
        if from == to {
            return true;
        }
        let range = &mut self.edit()[from.min(to)..=from.max(to)];
        if from < to {
            range.rotate_left(1);
        } else {
            range.rotate_right(1);
        }
        true
    }

    /// Resolve a popup against the current queue under the same lock as
    /// its edit. The popup can still name an entry that has disappeared.
    fn dispatch(&mut self, list: &mut List, button: NavButton, axis: NavMenu) -> Selection {
        let command = list.navigate(button, axis);
        let mut song = Song::default();
        let mut changed = false;
        let update = match command {
            Effect::Idle => Update::Idle,
            Effect::Pause => Update::Pause,
            Effect::Show => Update::Show,
            Effect::PlayNext => Update::PlayNext,
            Effect::Shuffle => Update::Shuffle,
            Effect::Browse => Update::Browse,
            Effect::Play(id) => {
                if let Some(index) = self.position(id) {
                    song = self.take(index);
                    changed = true;
                    Update::Play
                } else {
                    Update::Rebuild
                }
            }
            Effect::MoveUp(id) | Effect::MoveDown(id) => {
                if let Some(index) = self.position(id) {
                    let other = if matches!(command, Effect::MoveUp(_)) {
                        index.checked_sub(1)
                    } else {
                        Some(index + 1).filter(|&i| i < self.songs.len())
                    };
                    if let Some(other) = other {
                        self.edit().swap(index, other);
                        changed = true;
                    }
                }
                Update::Rebuild
            }
            Effect::Remove(id) => {
                if let Some(index) = self.position(id) {
                    changed = self.remove(index);
                }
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

    // Check and apply the edit under the same queue lock. Older web clients
    // send only a position and cannot detect a stale playlist.
    fn matches(&self, index: usize, expected: Option<u64>) -> bool {
        self.songs
            .get(index)
            .is_some_and(|row| expected.is_none_or(|id| id == row.id))
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.songs.iter().position(|row| row.id == id)
    }

    // Only copy chart handles if a frame still observes the old order.
    fn edit(&mut self) -> &mut Vec<Entry> {
        self.dirty = true;
        Arc::make_mut(&mut self.songs)
    }

    fn clear(&mut self) {
        self.pending = Arc::default();
        self.dirty = true;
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
        self.edit().remove(index).song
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
