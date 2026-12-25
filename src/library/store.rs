//! A reload owns its cache index, independent of the last browser snapshot.
//! Only the loader accesses Refresh. Store synchronizes publication of
//! song handles. Each published song guards edits to its own chart.
use super::{
    Event, Live,
    cache::save_while,
    types::{Cache, Header},
};
use crate::assets::types::Name;
use crate::library::Song;
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

// Only one scan can be active. A single atomic transition publishes completion
// and arms one notification, so a new scan cannot inherit an old alert.
const IDLE: u8 = 0;
const SCANNING: u8 = 1;
const FINISHED: u8 = 2;
const NOTIFIED: u8 = 3;
const CANCELLED: u8 = 4;

struct ScanState {
    status: AtomicU8,
    songs: Store,
    roots: Mutex<Vec<std::path::PathBuf>>,
    browser: Mutex<()>,
    #[cfg(feature = "webserver")]
    previous: Mutex<Option<Arc<Vec<Live>>>>,
    #[cfg(feature = "webserver")]
    metadata_changed: AtomicBool,
}

#[derive(Clone)]
pub struct Progress(Arc<ScanState>);

impl Default for Progress {
    fn default() -> Self {
        Self(Arc::new(ScanState {
            status: AtomicU8::new(IDLE),
            songs: Store::default(),
            roots: Mutex::default(),
            browser: Mutex::default(),
            #[cfg(feature = "webserver")]
            previous: Mutex::default(),
            #[cfg(feature = "webserver")]
            metadata_changed: AtomicBool::default(),
        }))
    }
}

pub fn progress() -> Box<Progress> {
    Box::default()
}

impl Progress {
    pub(crate) fn lock_browser(&self) -> MutexGuard<'_, ()> {
        self.0.browser.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn song_roots(&self) -> MutexGuard<'_, Vec<std::path::PathBuf>> {
        self.0.roots.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn songs(&self) -> &Store {
        &self.0.songs
    }

    // A rescan publishes incrementally to the desktop. Web requests keep
    // seeing the previous list until the loader drops its reload guard.
    #[cfg(feature = "webserver")]
    pub(crate) fn web_songs(&self) -> Arc<Vec<Live>> {
        self.0
            .previous
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| self.songs().snapshot())
    }

    // Reloading a single chart in place preserves the list identity. The
    // HTTP worker is the sole consumer of this separate invalidation flag.
    #[cfg(feature = "webserver")]
    pub(crate) fn metadata_changed(&self) {
        self.0.metadata_changed.store(true, Ordering::Release);
    }

    #[cfg(feature = "webserver")]
    pub(crate) fn take_metadata_change(&self) -> bool {
        self.0.metadata_changed.swap(false, Ordering::AcqRel)
    }

    pub fn start(&self) -> bool {
        let mut state = self.0.status.load(Ordering::Acquire);
        while matches!(state, IDLE | FINISHED | NOTIFIED) {
            match self
                .0
                .status
                .compare_exchange(state, SCANNING, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return true,
                Err(actual) => state = actual,
            }
        }
        false
    }
    pub fn running(&self) -> bool {
        self.0.status.load(Ordering::Acquire) == SCANNING
    }
    pub fn cancel(&self) {
        self.0.status.store(CANCELLED, Ordering::Release);
    }
    pub fn finish(&self) {
        let _ = self
            .0
            .status
            .compare_exchange(SCANNING, FINISHED, Ordering::Release, Ordering::Relaxed);
    }
    pub fn done(&self) -> bool {
        matches!(self.0.status.load(Ordering::Acquire), FINISHED | NOTIFIED)
    }
    pub fn take_notice(&self) -> bool {
        self.0.status.load(Ordering::Acquire) == FINISHED
            && self
                .0
                .status
                .compare_exchange(FINISHED, NOTIFIED, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
    }
}

/// The desktop moves this value into the loading thread. Dropping it
/// also completes the attempt if thread creation fails or the worker exits
/// early. A rejected request never owns the active scan's completion.
pub struct Reload {
    pub(super) state: Progress,
    pub(super) folders: Vec<Name>,
}

impl Progress {
    pub(crate) fn begin(&self, folders: Vec<Name>) -> Option<Reload> {
        if !self.start() {
            return None;
        }
        #[cfg(feature = "webserver")]
        {
            let previous = self.songs().snapshot();
            if !previous.is_empty() {
                *self.0.previous.lock().unwrap_or_else(|e| e.into_inner()) = Some(previous);
            }
        }
        Some(Reload {
            state: self.clone(),
            folders,
        })
    }
}

impl Drop for Reload {
    fn drop(&mut self) {
        #[cfg(feature = "webserver")]
        let _retired = self.state.0.previous.lock().unwrap_or_else(|e| e.into_inner()).take();
        self.state.finish();
    }
}

// A matching cache row is consumed exactly once. Repeated roots retain
// only the live handle and the timestamp used to check the file again.
pub enum Cached {
    Stale,
    Saved { header: Box<Header>, random_index: i32 },
    Live { chart: Song, mtime: i64 },
}

impl Cached {
    pub fn mtime(&self) -> i64 {
        match self {
            Self::Stale => 0,
            Self::Saved { header, .. } => header.mtime,
            Self::Live { mtime, .. } => *mtime,
        }
    }
}

// Do not retain the metadata of a zero-timestamp song. Its presence still
// affects diagnostics, random indices and the stat on the next visit.
pub(super) enum Candidate {
    Stale(Vec<u8>),
    Saved(Box<Header>),
}

impl From<Header> for Candidate {
    fn from(header: Header) -> Self {
        // A missing backing file can be restored without touching the chart.
        if header.mtime == 0 || header.status == i32::from(super::types::LoadStatus::ParserError) {
            Self::Stale(header.filename.into_bytes())
        } else {
            Self::Saved(Box::new(header))
        }
    }
}

pub struct Refresh {
    previous: HashMap<Vec<u8>, (usize, Cached)>,
    pub(super) dirty: bool,
    headers: Vec<Header>,
}

pub fn refresh(capacity: usize) -> Box<Refresh> {
    Box::new(Refresh {
        previous: HashMap::with_capacity(capacity),
        dirty: capacity == 0,
        headers: Vec::with_capacity(capacity),
    })
}

impl Refresh {
    pub fn remember(&mut self, header: Header, random_index: i32) {
        self.insert(header.into(), random_index);
    }

    fn insert(&mut self, song: Candidate, random_index: i32) {
        let (key, entry) = match song {
            Candidate::Stale(path) => (path, Cached::Stale),
            Candidate::Saved(header) => (
                header.filename.as_bytes().to_vec(),
                Cached::Saved { header, random_index },
            ),
        };
        let position = self.previous.len();
        self.dirty |= self.previous.insert(key, (position, entry)).is_some();
    }

    pub fn lookup(&self, filename: &[u8]) -> Option<&Cached> {
        self.previous.get(filename).map(|(_, row)| row)
    }

    pub fn capture(&mut self, header: Header) {
        self.headers.push(header);
    }

    pub fn save(&mut self, path: impl AsRef<std::path::Path>, state: &Progress) -> io::Result<()> {
        if state.running() {
            save_while(path.as_ref(), std::mem::take(&mut self.headers), || state.running())?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Store {
    songs: RwLock<Arc<Vec<Live>>>,
    changed: AtomicBool,
}

pub fn store() -> Box<Store> {
    Box::default()
}

impl Store {
    pub fn clear(&self) {
        let retired = {
            let mut rows = self.songs.write().unwrap_or_else(|e| e.into_inner());
            self.changed.store(true, Ordering::Release);
            std::mem::take(&mut *rows)
        };
        // Releasing the last chart can free all of its notes. Do that
        // outside the publication lock, including on an empty rescan.
        drop(retired);
    }

    pub(crate) fn publish(&self, id: u32, song: Song) {
        loop {
            let previous = {
                let mut rows = self.songs.write().unwrap_or_else(|e| e.into_inner());
                if let Some(unique) = Arc::get_mut(&mut rows) {
                    unique.push(Live { id, song });
                    self.changed.store(true, Ordering::Release);
                    return;
                }
                Arc::clone(&rows)
            };

            // A browser or export still holds this prefix. Copy the handles
            // outside the write lock so a frame can read the previous list.
            let mut next = Vec::with_capacity((previous.len() * 2).max(4));
            next.extend_from_slice(&previous);
            let mut rows = self.songs.write().unwrap_or_else(|e| e.into_inner());
            if Arc::ptr_eq(&rows, &previous) {
                next.push(Live { id, song });
                *rows = Arc::new(next);
                self.changed.store(true, Ordering::Release);
                return;
            }
            // Another writer replaced the prefix while we were copying it.
            // Retry from that list. Never restore rows removed by clear().
        }
    }

    /// The frame loop can check for publications without waiting for a scan.
    pub fn changed(&self) -> bool {
        self.changed.load(Ordering::Acquire)
    }

    pub fn count(&self) -> usize {
        self.songs.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn snapshot(&self) -> Arc<Vec<Live>> {
        self.songs.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn read_changes(&self) -> Arc<Vec<Live>> {
        // Acknowledge only the rows copied under this lock. The loader
        // must publish the next change after the guard is released.
        let rows = self.songs.read().unwrap_or_else(|e| e.into_inner());
        self.changed.store(false, Ordering::Release);
        Arc::clone(&rows)
    }
}

impl Progress {
    pub fn index_cache(&self, cache: Cache, random: impl FnMut() -> i32) -> Box<Refresh> {
        self.index_rows(cache.songs.into_iter().map(Candidate::from), random)
    }

    pub(super) fn index_rows(
        &self,
        rows: impl ExactSizeIterator<Item = Candidate>,
        mut random: impl FnMut() -> i32,
    ) -> Box<Refresh> {
        let mut index = refresh(rows.len());
        for mut row in rows {
            if !self.running() {
                break;
            }
            // The cache stores headers only. Repair full-song status on disk
            // as well as in memory, even if every file still matches.
            if let Candidate::Saved(header) = &mut row
                && header.status > 1
            {
                header.status = 1;
                index.dirty = true;
            }
            // Only consume randomness after parsing the complete file.
            // Duplicates and stale entries each take one draw.
            index.insert(row, random());
        }
        index
    }
}

impl Refresh {
    /// Match each chart before publishing its live object. A repeated root
    /// sees the same cached object but still contributes a row to the output.
    pub fn walk(
        &mut self,
        root: &std::path::Path,
        progress: &Progress,
        mut visit: impl FnMut(&Event, Option<&mut Cached>, &mut Vec<Header>) -> io::Result<()>,
    ) -> io::Result<()> {
        for entry in events(root, progress)? {
            let (cached, headers) = self.entry(&entry);
            visit(&entry, cached, headers)?;
        }
        Ok(())
    }

    pub(super) fn needs_save(&self) -> bool {
        self.dirty || self.headers.len() != self.previous.len()
    }

    pub(super) fn entry(&mut self, entry: &Event) -> (Option<&mut Cached>, &mut Vec<Header>) {
        let cached = match entry {
            Event::File(path) => self.previous.get_mut(path.as_os_str().as_encoded_bytes()),
            _ => None,
        };
        // A different traversal order affects the next scan's random draws.
        if let Some((position, _)) = &cached {
            self.dirty |= *position != self.headers.len();
        }
        (cached.map(|(_, row)| row), &mut self.headers)
    }
}

pub(super) fn events<'a>(
    root: &'a std::path::Path,
    progress: &'a Progress,
) -> io::Result<impl Iterator<Item = Event> + 'a> {
    let mut files = super::scan(root)?;
    Ok(std::iter::from_fn(move || {
        while progress.running() {
            match files.next()? {
                Ok(Event::Continue) => continue,
                Ok(entry) => return Some(entry),
                Err(error) => {
                    // The iterator has consumed this child. Its siblings
                    // are still reachable even if the child could not open.
                    use crate::logging::{Level, System, record};
                    record(
                        System::Songs,
                        Level::Warning,
                        format!("Skipping entry under {}: {error}", root.display()).as_bytes(),
                    );
                }
            }
        }
        None
    }))
}

#[cfg(test)]
mod reload_tests {
    use super::*;

    #[test]
    fn rejected_reloads_cannot_finish_the_active_one() {
        let state = progress();
        let request = state.begin(Vec::new()).unwrap();
        assert!(state.begin(Vec::new()).is_none());
        assert!(state.running());
        assert!(!state.take_notice());
        std::thread::spawn(move || drop(request)).join().unwrap();
        assert!(state.done());
        assert!(state.take_notice());
        assert!(!state.take_notice());
    }

    #[test]
    fn failed_thread_start_releases_the_scan_and_shutdown_suppresses_completion() {
        let state = progress();
        let first = state.begin(Vec::new()).unwrap();
        drop(first);
        let second = state.begin(Vec::new()).unwrap();
        state.cancel();
        drop(second);
        assert!(!state.done());
        assert!(!state.take_notice());
        assert!(state.begin(Vec::new()).is_none());
    }
}

#[cfg(test)]
mod snapshot_tests {
    use super::*;
    #[test]
    fn loader_publications_during_filtering_remain_pending() {
        let progress = progress();
        let store = progress.songs();
        let chart = |id| Song::new(crate::library::empty_chart(id));
        store.publish(0, chart(1));
        let previous = store.read_changes();
        assert!(!store.changed());
        std::thread::scope(|scope| {
            let scan = progress.begin(Vec::new()).unwrap();
            let loader = scope.spawn(move || {
                let songs = scan.state.songs();
                songs.clear();
                songs.publish(1, chart(2));
                songs.publish(2, chart(3));
            });
            assert_eq!(previous[0].song.read().random_index, 1);
            loader.join().unwrap();
        });
        // A fallback or export reads without acknowledging a browser update.
        let export = store.snapshot();
        assert!(progress.done());
        assert_eq!(export.len(), 2);
        assert!(store.changed());
        assert_eq!(store.read_changes()[1].song.read().random_index, 3);
        assert!(!store.changed());
    }

    #[test]
    fn unchanged_browser_and_export_views_share_rows_until_publication() {
        let store = Store::default();
        let chart = |id| Song::new(crate::library::empty_chart(id));
        store.publish(3, chart(1));
        let browser = store.read_changes();
        let export = store.snapshot();
        assert_eq!(browser.as_ptr(), export.as_ptr());
        store.publish(4, chart(2));
        assert!(store.changed());
        assert_eq!(browser.len(), 1);
        assert_eq!(export.len(), 1);
        let refreshed = store.read_changes();
        assert_ne!(browser.as_ptr(), refreshed.as_ptr());
        assert_eq!(refreshed[0].song.identity(), browser[0].song.identity());
        assert_eq!(refreshed[1].song.read().random_index, 2);
        store.clear();
        assert!(store.snapshot().is_empty());
        assert_eq!(refreshed.len(), 2);
    }

    #[test]
    fn concurrent_publications_preserve_the_snapshot_and_each_append() {
        let store = Store::default();
        let start = std::sync::Barrier::new(2);
        let first = Song::new(crate::library::empty_chart(0));
        store.publish(5, first.clone());
        let original = store.read_changes();
        std::thread::scope(|scope| {
            for id in [1, 2] {
                let store = &store;
                let start = &start;
                scope.spawn(move || {
                    let chart = Song::new(crate::library::empty_chart(id));
                    for _ in 0..64 {
                        let snapshot = store.snapshot();
                        start.wait();
                        store.publish(id as u32, chart.clone());
                        drop(snapshot);
                    }
                });
            }
        });
        assert!(store.changed());
        assert_eq!(original.len(), 1);
        assert_eq!(original[0].song, first);
        let current = store.read_changes();
        let mut counts = [0; 3];
        for row in current.iter() {
            counts[row.song.read().random_index as usize] += 1;
        }
        assert_eq!(counts, [1, 64, 64]);
    }

    #[test]
    fn published_charts_keep_identity_and_survive_a_rescan() {
        let store = Store::default();
        let chart = Song::new(crate::library::empty_chart(42));
        store.publish(7, chart.clone());
        store.publish(7, chart);
        let rows = store.read_changes();
        store.clear();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].song, rows[1].song);
        assert_eq!(rows[0].song.read().random_index, 42);
    }
}
