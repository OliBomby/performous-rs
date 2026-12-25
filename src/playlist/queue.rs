use super::{Effect, List, NavButton, NavMenu, Selection, Update, cache, fair::Fair};
use crate::game::ScreenId;
use crate::library::{ChartRead, Song, Store, types::Chart};
use crate::settings;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum PlayMode {
    Direct,
    #[default]
    Playlist,
}

/// The selection belongs to the desktop, independent of later queue edits.
/// Keep the original chart for score entry until the next round is graded.
#[derive(Default)]
pub(crate) struct NowPlaying {
    mode: PlayMode,
    stage: Option<Song>,
    scores: Option<Song>,
}

impl NowPlaying {
    pub(crate) fn select_song(&mut self, song: Song, mode: PlayMode) {
        self.mode = mode;
        self.stage = Some(song);
    }

    pub(crate) fn allows_autoplay(&self) -> bool {
        self.mode == PlayMode::Playlist
    }

    pub(crate) fn after_song(&self, queue: &Queue) -> ScreenId {
        if self.mode == PlayMode::Direct && queue.empty() {
            ScreenId::Songs
        } else {
            ScreenId::Playlist
        }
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
    pub(super) singer: Option<String>,
    pub(crate) duration: f64,
}

// Probe outside the queue and chart locks. A missing duration must not
// make an entire list free or confirm it all at once.
fn duration(song: &Song) -> f64 {
    let chart = song.read();
    let cached = chart.cached_duration();
    if cached.is_finite() && cached >= 1. {
        return cached;
    }
    let path = chart.music.backing_audio().to_vec();
    drop(chart);
    if !path.is_empty()
        && let Ok(seconds) = crate::library::types::Chart::probe_duration(&path)
        && seconds.is_finite()
        && seconds >= 1.
    {
        let chart = song.read();
        if chart.music.backing_audio() == path {
            chart.set_cached_duration(seconds);
        }
        return seconds;
    }
    180.
}

#[derive(Default)]
pub struct Snapshot {
    entries: Arc<Vec<Entry>>,
    pub(crate) confirmed: usize,
    #[cfg(feature = "webserver")]
    pub(crate) first_start: f64,
    #[cfg(feature = "webserver")]
    pub(crate) gap: f64,
}

impl Snapshot {
    pub fn items(&self) -> &[Entry] {
        &self.entries
    }
}

// EntryId makes a round trip through JavaScript's Number in the phone UI.
const ENTRY_ID_SPACE: u64 = 1 << 53;

struct State {
    songs: Arc<Vec<Entry>>,
    next_id: u64,
    pending: Arc<[cache::CachedEntry]>,
    dirty: bool,
    fair: Fair,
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
            fair: Fair::default(),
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
        let songs: Vec<_> = cache::resolve(&pending, library)
            .into_iter()
            .map(|(song, name)| (duration(&song), song, name))
            .collect();
        self.update(|state| {
            if state.pending.is_empty() {
                return;
            }
            state.pending = Arc::default();
            let count = songs.len();
            for (seconds, song, requested_by) in songs {
                let entry = state.new_entry(song, requested_by, seconds);
                state.edit().push(entry);
            }
            state.edit().rotate_right(count);
            if count > 0 {
                // Restore the saved order, including any guests ahead of a host song.
                if let Some(last) = state.songs.iter().rposition(|e| e.singer.is_none()) {
                    state.fair.confirmed = state.fair.confirmed.max(last + 1);
                }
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
        state.confirm();
        let State { fair, songs, .. } = &mut *state;
        fair.settle(songs);
        let result = edit(&mut state);
        if state.dirty {
            state.confirm();
        }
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
        let mut state = self.lock();
        state.confirm();
        #[cfg(feature = "webserver")]
        let gap = f64::from(settings::playlist_timeout());
        Snapshot {
            entries: Arc::clone(&state.songs),
            confirmed: state.fair.confirmed,
            #[cfg(feature = "webserver")]
            first_start: state.fair.first_start(gap),
            #[cfg(feature = "webserver")]
            gap,
        }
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

    /// Decide whether to play directly under the same lock as incoming requests.
    pub(crate) fn play_or_enqueue(&self, song: Song) -> Option<Song> {
        let seconds = duration(&song);
        self.update(|state| {
            if state.songs.is_empty() {
                let entry = state.new_entry(song, None, seconds);
                state.fair.start(&entry);
                Some(entry.song)
            } else {
                state.push(song, None, seconds);
                None
            }
        })
    }

    pub fn push(&self, song: Song) {
        self.push_request(song, None);
    }

    pub(crate) fn push_request(&self, song: Song, requested_by: Option<String>) {
        let seconds = duration(&song);
        self.update(|state| state.push(song, requested_by, seconds));
    }

    pub(crate) fn progress(&self, position: f64, seek: f64, length: f64) {
        let mut state = self.lock();
        state.fair.progress(position, seek, length);
        state.confirm();
    }

    pub(crate) fn finish(&self) {
        self.update(|state| {
            if state.fair.finish() {
                state.plan();
            }
        });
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
    fn confirm(&mut self) {
        self.fair.confirm(
            &self.songs,
            settings::confirmation_horizon(),
            f64::from(settings::playlist_timeout()),
        );
    }

    fn plan(&mut self) {
        // Host slots and each guest's own order are fixed. Only competing
        // guests can change the order of the remaining requests.
        let mut guests = self.songs[self.fair.confirmed..]
            .iter()
            .filter_map(|entry| entry.singer.as_deref());
        if let Some(first) = guests.next()
            && guests.any(|name| name != first)
        {
            self.dirty = true;
            self.fair.replan(Arc::make_mut(&mut self.songs));
        }
    }

    fn push(&mut self, song: Song, requested_by: Option<String>, duration: f64) {
        let entry = self.new_entry(song, requested_by, duration);
        if entry.singer.is_some() {
            self.edit().push(entry);
            self.plan();
        } else {
            // Host additions extend the confirmed prefix without reshuffling guests.
            let position = self.fair.confirmed;
            self.edit().insert(position, entry);
            self.fair.confirmed += 1;
        }
    }

    fn new_entry(&mut self, song: Song, requested_by: Option<String>, duration: f64) -> Entry {
        let id = self.next_id;
        self.next_id = (id + 1) % ENTRY_ID_SPACE;
        Entry {
            id,
            song,
            singer: requested_by
                .as_deref()
                .map(|name| name.trim().to_lowercase()),
            requested_by,
            duration,
        }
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
                    Update::Play(self.take(index).unwrap())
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
        self.fair.confirmed = 0;
        self.pending = Arc::default();
        self.dirty = true;
        if let Some(songs) = Arc::get_mut(&mut self.songs) {
            songs.clear();
        } else {
            self.songs = Arc::default();
        }
    }

    fn take(&mut self, index: usize) -> Option<Song> {
        let entry = self.extract(index)?;
        self.fair.start(&entry);
        self.plan();
        Some(entry.song)
    }

    fn extract(&mut self, index: usize) -> Option<Entry> {
        if index >= self.songs.len() {
            return None;
        }
        if index < self.fair.confirmed {
            self.fair.confirmed -= 1;
        }
        Some(self.edit().remove(index))
    }

    fn remove(&mut self, index: usize) -> bool {
        if self.extract(index).is_none() {
            return false;
        }
        self.plan();
        true
    }

    fn swap(&mut self, from: usize, to: usize) {
        if from != to && from.max(to) < self.songs.len() {
            self.edit().swap(from, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::empty_chart;

    fn add(state: &mut State, name: &str, seconds: f64, horizon: f64) {
        state.fair.settle(&state.songs);
        state.push(Song::new(empty_chart(0)), Some(name.into()), seconds);
        state.fair.confirm(&state.songs, horizon, 0.);
    }

    fn names(state: &State) -> Vec<&str> {
        state
            .songs
            .iter()
            .map(|row| row.singer.as_deref().unwrap())
            .collect()
    }

    #[test]
    fn host_songs_extend_the_confirmed_queue_at_every_horizon() {
        for (horizon, boundary) in [(0., 0), (480., 3), (f64::INFINITY, 4)] {
            let mut state = State::default();
            for name in ["Alice", "Bob", "Charlie", "Dave"] {
                add(&mut state, name, 240., horizon);
            }
            assert_eq!(state.fair.confirmed, boundary);
            let guests = state.songs.clone();
            let first = Song::new(empty_chart(0));
            let second = Song::new(empty_chart(1));
            state.push(first.clone(), None, 300.);
            state.push(second.clone(), None, 300.);
            assert_eq!(state.fair.confirmed, boundary + 2);
            assert_eq!(state.songs[boundary].song, first);
            assert_eq!(state.songs[boundary + 1].song, second);
            assert!(
                state
                    .songs
                    .iter()
                    .filter(|e| e.singer.is_some())
                    .map(|e| e.id)
                    .eq(guests.iter().map(|e| e.id))
            );

            add(&mut state, "Eve", 60., horizon);
            assert_eq!(state.songs[boundary].song, first);
            assert_eq!(state.songs[boundary + 1].song, second);
            assert_eq!(
                state.songs[boundary + 2].requested_by.as_deref(),
                Some("Eve")
            );
        }
    }

    #[test]
    fn host_additions_respect_manual_moves_and_can_be_moved_back() {
        let queue = Queue::default();
        let song = || {
            let chart = empty_chart(0);
            chart.set_cached_duration(600.);
            Song::new(chart)
        };
        for name in ["Alice", "Alice", "Bob"] {
            queue.push_request(song(), Some(name.into()));
        }
        queue.move_song(2, 1);
        let before = queue.snapshot();
        assert_eq!(before.confirmed, 1);
        queue.push(song());
        let after = queue.snapshot();
        assert_eq!(after.confirmed, 2);
        assert_eq!(after.items()[0].id, before.items()[0].id);
        assert_eq!(after.items()[1].requested_by, None);
        assert_eq!(after.items()[2].id, before.items()[1].id);
        assert_eq!(after.items()[3].id, before.items()[2].id);

        queue.move_song(1, 3);
        queue.push_request(song(), Some("Charlie".into()));
        assert_eq!(queue.snapshot().items()[3].id, after.items()[1].id);
        queue.remove(0);
        assert_eq!(queue.snapshot().items()[2].id, after.items()[1].id);
    }

    #[test]
    fn preloading_gives_one_turn_per_name_before_repeats() {
        let mut state = State::default();
        for name in ["Alice", " ALICE ", "alice", "Bob", "Bob", "Dave"] {
            add(&mut state, name, 240., 480.);
        }
        // Three starts at 0, 4 and 8 minutes were already promised.
        assert_eq!(
            names(&state),
            ["alice", "alice", "alice", "bob", "dave", "bob"]
        );
        assert_eq!(state.fair.confirmed, 3);
        let before = state.songs[2].id;
        assert!(state.remove(0));
        assert_eq!(state.songs[1].id, before);
        assert_eq!(state.fair.confirmed, 2);
        // Cancellation returns the first turn if no other song is committed.
        assert!(state.remove(0));
        assert!(state.remove(0));
        add(&mut state, "Alice", 120., 0.);
        assert_eq!(names(&state), ["alice", "bob", "dave", "bob"]);
    }

    #[test]
    fn zero_is_flexible_and_infinity_locks_submission_order() {
        for (horizon, expected, count) in [
            (0., ["b", "a", "a"], 0),
            (f64::INFINITY, ["a", "a", "b"], 3),
        ] {
            let mut state = State::default();
            add(&mut state, "A", 600., horizon);
            let first = state.songs[0].id;
            add(&mut state, "A", 60., horizon);
            add(&mut state, "B", 240., horizon);
            assert_eq!(names(&state), expected);
            assert_eq!(state.fair.confirmed, count);
            assert_eq!(
                state
                    .songs
                    .iter()
                    .find(|e| e.singer.as_deref() == Some("a"))
                    .unwrap()
                    .id,
                first
            );
        }
    }

    #[test]
    fn active_song_and_gap_count_towards_confirmation_but_shrinking_keeps_promises() {
        let mut state = State::default();
        add(&mut state, "A", 720., 0.);
        state.take(0);
        add(&mut state, "A", 60., 0.);
        state.fair.progress(254., 0., 720.);
        state.fair.confirm(&state.songs, 480., 15.);
        assert_eq!(state.fair.confirmed, 0);
        state.fair.progress(255., 0., 720.);
        state.fair.confirm(&state.songs, 480., 15.);
        assert_eq!(state.fair.confirmed, 1);
        add(&mut state, "B", 60., 0.);
        assert_eq!(names(&state), ["a", "b"]);
        assert_eq!(state.fair.confirmed, 1);
    }

    #[test]
    fn airtime_survives_an_empty_queue_and_newcomers_beat_repeat_turns() {
        let mut state = State::default();
        add(&mut state, "Long", 480., 0.);
        state.take(0);
        add(&mut state, "Short", 120., 0.);
        state.fair.progress(480., 0., 480.);
        state.fair.settle(&state.songs);
        state.fair.finish();
        state.take(0);
        add(&mut state, "LONG", 480., 0.);
        state.fair.progress(120., 0., 120.);
        state.fair.settle(&state.songs);
        state.fair.finish();
        for _ in 0..4 {
            add(&mut state, "short", 120., 0.);
        }
        add(&mut state, "New", 720., 0.);
        assert_eq!(
            names(&state),
            ["new", "short", "short", "short", "short", "long"]
        );
    }
}
