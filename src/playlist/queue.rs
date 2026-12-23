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
pub(crate) struct NowPlaying {
    stage: Option<Song>,
    scores: Option<Song>,
}

impl NowPlaying {
    pub(crate) fn select_song(&mut self, song: Song) {
        self.stage = Some(song);
    }

    pub(crate) fn begin_entry(&mut self) {
        self.scores = self.stage.clone();
    }

    pub(crate) fn stage_song(&self) -> Result<&Song, &'static str> {
        self.stage.as_ref().ok_or("Missing song for gameplay")
    }

    pub(crate) fn stage_chart(&self) -> Result<ChartRead<'_>, &'static str> {
        Ok(self.stage_song()?.read())
    }

    pub(crate) fn edit_stage(
        &mut self,
    ) -> Result<std::sync::RwLockWriteGuard<'_, Chart>, &'static str> {
        Ok(self
            .stage
            .as_mut()
            .ok_or("Missing song for gameplay")?
            .edit())
    }

    pub(crate) fn score_chart(&self) -> Result<ChartRead<'_>, &'static str> {
        Ok(self.score_song()?.read())
    }

    pub(crate) fn score_song(&self) -> Result<&Song, &'static str> {
        self.scores
            .as_ref()
            .ok_or("Missing song for player selection")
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
    pub requested_by: Option<String>,
}

#[derive(Default)]
pub struct Snapshot(Arc<Vec<Entry>>);

impl Snapshot {
    pub fn items(&self) -> &[Entry] {
        &self.0
    }
}

// EntryId makes a round trip through JavaScript's Number in the phone UI.
const ENTRY_ID_SPACE: u64 = 1 << 53;

struct State {
    songs: Arc<Vec<Entry>>,
    next_id: u64,
    pending: Arc<[cache::CachedEntry]>,
    dirty: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            songs: Arc::default(),
            // A phone can keep a dialog open across a game restart. Give each
            // queue a random starting ID, including before restoring its songs.
            next_id: fastrand::u64(0..ENTRY_ID_SPACE),
            pending: Arc::default(),
            dirty: false,
        }
    }
}

impl Queue {
    pub(crate) fn cached(directory: &Path) -> Self {
        let path = directory.join("Playlist.json");
        Self {
            state: Mutex::new(State {
                pending: cache::load(&path).into(),
                ..State::default()
            }),
            edited: AtomicBool::default(),
            cache: Some(Mutex::new(path)),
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
            for (song, requested_by) in songs {
                state.push(song, requested_by);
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
        self.push_request(song, None);
    }

    pub(crate) fn push_request(&self, song: Song, requested_by: Option<String>) {
        self.update(|state| state.push(song, requested_by));
    }

    pub fn take(&self, index: usize) -> Option<Song> {
        self.update(|state| state.take(index))
    }

    pub fn remove(&self, index: usize) -> bool {
        self.remove_at(index, None)
    }

    pub(crate) fn remove_at(&self, index: usize, expected: Option<u64>) -> bool {
        self.update(|state| state.matches(index, expected) && state.remove(index))
    }

    pub fn swap(&self, from: usize, to: usize) {
        self.update(|state| state.swap(from, to));
    }

    pub fn move_song(&self, from: usize, to: usize) {
        self.move_from(from, to, None);
    }

    pub(crate) fn move_from(&self, from: usize, to: usize, expected: Option<u64>) -> bool {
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
    fn push(&mut self, song: Song, requested_by: Option<String>) {
        let id = self.next_id;
        self.next_id = (id + 1) % ENTRY_ID_SPACE;
        self.edit().push(Entry {
            id,
            song,
            requested_by,
        });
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
                    changed = true;
                    Update::Play(self.edit().remove(index).song)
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
        Selection { update, changed }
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

    fn take(&mut self, index: usize) -> Option<Song> {
        (index < self.songs.len()).then(|| self.edit().remove(index).song)
    }

    fn remove(&mut self, index: usize) -> bool {
        self.take(index).is_some()
    }

    fn swap(&mut self, from: usize, to: usize) {
        if from != to && from.max(to) < self.songs.len() {
            self.edit().swap(from, to);
        }
    }
}
