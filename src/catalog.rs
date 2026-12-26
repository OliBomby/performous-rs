//! Persistent song IDs. Chart paths identify versions and metadata matches
//! legacy rows. The scan and scorebook share the index, but
//! no catalog row can escape the read guard on a live index.
mod date;
mod matching;
pub(crate) use date::DateColumn;
mod prefixes;
use crate::library::Song;
use crate::library::types::Chart;
pub use prefixes::Prefixes;
pub(crate) use prefixes::prefixes;
use smallvec::SmallVec;
use std::collections::{BTreeMap, HashMap, hash_map::Entry};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use types::Text;

pub mod types {

    pub struct Text;
    pub type ChartText = Text;

    pub use crate::database::types::Song as SavedSong;

    pub struct Alphabet {
        pub lower: [u8; 256],
        pub space: [bool; 256],
    }

    impl Alphabet {
        pub(crate) fn classic() -> Self {
            Self {
                lower: std::array::from_fn(|i| (i as u8).to_ascii_lowercase()),
                // The classic ctype facet includes vertical tab.
                space: std::array::from_fn(|i| (i as u8).is_ascii_whitespace() || i == 11),
            }
        }
    }
}

pub struct Record {
    pub id: u32,
    pub artist: String,
    pub title: String,
    pub broken: bool,
    gap_ms: i32,
    filename: Arc<[u8]>,
    pub song: Option<Song>,
}

#[derive(Clone, Default)]
pub struct SongIndex(Arc<RwLock<Catalog>>);

impl Text {
    pub(crate) fn settings(&self) -> &'static crate::settings::Registry {
        crate::settings::desktop_settings()
    }

    pub(crate) fn keys<'a>(&self, artist: &'a str, title: &'a str) -> Result<crate::encoding::Keys<'a>, String> {
        crate::encoding::sort_keys(self.settings(), artist.as_bytes(), title.as_bytes())
            .map_err(|error| error.to_string())
    }

    fn equal(&self, key: &[u8], value: &str) -> Result<bool, String> {
        crate::encoding::case_equal(key, value.as_bytes(), true)
    }
}

impl SongIndex {
    fn read(&self) -> RwLockReadGuard<'_, Catalog> {
        self.0.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Catalog> {
        self.0.write().unwrap_or_else(|e| e.into_inner())
    }

    pub fn count(&self) -> usize {
        self.read().records.len()
    }

    pub fn saved_songs(&self) -> Vec<types::SavedSong> {
        self.read().saved_songs()
    }

    pub fn restore(&self, rows: &[types::SavedSong], text: &Text) -> Result<(), String> {
        self.write().restore(rows, text)
    }

    pub fn add(
        &self,
        artist: &str,
        title: &str,
        broken: bool,
        has_id: bool,
        requested: u32,
        text: &Text,
    ) -> Result<u32, String> {
        self.write().add(artist, title, broken, has_id, requested, text)
    }

    pub fn lookup(&self, chart: &Chart, text: &Text) -> Result<Option<u32>, String> {
        self.read().matching_id(chart, |key, value| text.equal(key, value))
    }

    pub fn link(&self, song: Song, text: &Text) -> Result<u32, String> {
        self.write().link(song, text)
    }

    pub fn identify(&self, song: &Song) -> Result<u32, &'static str> {
        self.read().identify(song)
    }

    pub fn set_broken(&self, song: &Song, broken: bool) {
        self.write().set_broken(song, broken);
    }

    pub(crate) fn gap_ms(&self, song: &Song) -> i32 {
        let catalog = self.read();
        catalog.song_row(song).map_or(0, |i| catalog.records[i].gap_ms)
    }

    pub(crate) fn set_gap_ms(&self, song: &Song, gap_ms: i32) {
        let mut catalog = self.write();
        if let Some(i) = catalog.song_row(song) {
            catalog.records[i].gap_ms = gap_ms;
        }
    }

    pub fn label(&self, id: u32) -> String {
        let catalog = self.read();
        let Some(row) = catalog.find(id) else {
            return String::new();
        };
        match row.song.as_ref().map(Song::read) {
            Some(chart) => format!("{} - {}", chart.info.artist, chart.info.title),
            None => format!("{} - {}", row.artist, row.title),
        }
    }
}

#[derive(Default)]
pub struct Catalog {
    records: Vec<Record>,
    by_id: BTreeMap<u32, usize>,
    by_filename: HashMap<Arc<[u8]>, u32>,
    by_length: HashMap<(usize, usize), matching::Group>,
    // The catalog retains a shared owner for each address. These keys are
    // used for identity only and are removed before the owner is dropped.
    // A live chart normally has one ID. Duplicate links must report
    // the lowest ID and update every record when marked broken.
    linked: HashMap<usize, SmallVec<[u32; 2]>>,
}

impl Catalog {
    // A queued song can outlive a rescan that replaced its live object.
    // The correction still belongs to the same chart file.
    fn song_row(&self, song: &Song) -> Option<usize> {
        let id = self
            .identify(song)
            .ok()
            .or_else(|| self.by_filename.get(song.read().filename_bytes()).copied())?;
        self.by_id.get(&id).copied()
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn ordered(&self) -> Vec<usize> {
        self.by_id.values().copied().collect()
    }

    pub fn candidates(&self, artist_bytes: usize, title_bytes: usize) -> &[usize] {
        self.by_length
            .get(&(artist_bytes, title_bytes))
            .map_or(&[], |group| group.rows.as_slice())
    }

    pub fn find(&self, id: u32) -> Option<&Record> {
        self.by_id.get(&id).map(|&index| &self.records[index])
    }

    pub fn restore(&mut self, rows: &[types::SavedSong], text: &Text) -> Result<(), String> {
        self.records.reserve(rows.len());
        self.by_filename.reserve(rows.len());
        self.linked.reserve(rows.len());
        for row in rows {
            let id = if row.filename.is_empty() {
                self.add(&row.artist, &row.title, row.broken, true, row.id, text)?
            } else {
                self.insert_record(row.artist.clone(), row.title.clone(), row.broken, true, row.id)?
            };
            self.assign_filename(id, &row.filename);
            self.records[self.by_id[&id]].gap_ms = row.gap_ms;
        }
        Ok(())
    }

    pub fn add(
        &mut self,
        artist: &str,
        title: &str,
        broken: bool,
        has_id: bool,
        requested: u32,
        text: &Text,
    ) -> Result<u32, String> {
        let keys = text.keys(artist, title)?;
        let field =
            |key: std::borrow::Cow<'_, [u8]>| String::from_utf8(key.into_owned()).map_err(|_| "Invalid UTF-8 string");
        self.insert(field(keys.artist)?, field(keys.title)?, broken, has_id, requested)
            .map_err(String::from)
    }

    fn matching_id(
        &self,
        chart: &Chart,
        unicode_equal: impl Fn(&[u8], &str) -> Result<bool, String>,
    ) -> Result<Option<u32>, String> {
        if let Some(&id) = self.by_filename.get(chart.filename_bytes()) {
            return Ok(Some(id));
        }
        // Only rows without a path are eligible for legacy matching. Once
        // claimed, their scores must never appear on a second version.
        let keys = &chart.cache;
        let artist = keys.by_artist().get(..keys.artist_len).ok_or("Invalid artist key")?;
        let title = keys.by_title().get(..keys.title_len).ok_or("Invalid title key")?;
        let equal = |key: &[u8], value: &str| {
            if key == value.as_bytes() {
                Ok(true)
            } else if key.is_ascii() && value.is_ascii() {
                Ok(key.eq_ignore_ascii_case(value.as_bytes()))
            } else {
                unicode_equal(key, value)
            }
        };
        let Some(group) = self.by_length.get(&(artist.len(), title.len())) else {
            return Ok(None);
        };
        let (candidates, ascii) = group.lookup(&self.records, artist, title);
        for &index in candidates {
            let record = &self.records[index];
            if ascii.is_some_and(|id| id < record.id) {
                break;
            }
            if record.filename.is_empty() && equal(artist, &record.artist)? && equal(title, &record.title)? {
                return Ok(Some(record.id));
            }
        }
        Ok(ascii)
    }

    fn assign_filename(&mut self, id: u32, filename: &[u8]) {
        let row = &mut self.records[self.by_id[&id]];
        if row.filename.is_empty() && !filename.is_empty() {
            row.filename = Arc::from(filename);
            self.by_filename.entry(row.filename.clone()).or_insert(id);
        }
    }

    /// Attach the live chart and restore its flag under the same write lock.
    pub fn link(&mut self, song: Song, text: &Text) -> Result<u32, String> {
        let chart = song.read();
        let id = match self.matching_id(&chart, |key, value| text.equal(key, value))? {
            Some(id) => id,
            None if chart.filename.as_os_str().is_empty() => {
                self.add(&chart.info.artist, &chart.info.title, false, false, 0, text)?
            }
            None => self.insert_record(chart.info.artist.clone(), chart.info.title.clone(), false, false, 0)?,
        };
        self.assign_filename(id, chart.filename_bytes());
        drop(chart);
        if !self.attach(id, song) {
            return Err("Failed to link song".into());
        }
        Ok(id)
    }

    fn next_id(&self) -> Result<u32, &'static str> {
        match self.by_id.last_key_value() {
            None => Ok(0),
            Some((&u32::MAX, _)) => (0..u32::MAX)
                .find(|id| !self.by_id.contains_key(id))
                .ok_or("No song IDs available"),
            Some((&last, _)) => Ok(last + 1),
        }
    }

    pub fn insert(
        &mut self,
        artist: String,
        title: String,
        broken: bool,
        has_id: bool,
        requested: u32,
    ) -> Result<u32, &'static str> {
        let lengths = (artist.len(), title.len());
        let index = self.records.len();
        let id = self.insert_record(artist, title, broken, has_id, requested)?;
        self.by_length.entry(lengths).or_default().insert(&self.records, index);
        Ok(id)
    }

    // Only pathless records participate in legacy matching. Indexing new
    // file-backed rows by length makes same-length Unicode titles quadratic.
    fn insert_record(
        &mut self,
        artist: String,
        title: String,
        broken: bool,
        has_id: bool,
        requested: u32,
    ) -> Result<u32, &'static str> {
        let id = if has_id && !self.by_id.contains_key(&requested) {
            requested
        } else {
            self.next_id()?
        };
        let index = self.records.len();
        self.by_id.insert(id, index);
        self.records.push(Record {
            id,
            artist,
            title,
            broken,
            gap_ms: 0,
            filename: Arc::default(),
            song: None,
        });
        Ok(id)
    }

    pub fn attach(&mut self, id: u32, song: Song) -> bool {
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        let chart = song.read();
        let record = &mut self.records[index];
        if record.song.as_ref() != Some(&song) {
            if let Some(old) = &record.song
                && let Entry::Occupied(mut entry) = self.linked.entry(old.identity())
            {
                entry.get_mut().retain(|old| *old != id);
                if entry.get().is_empty() {
                    entry.remove();
                }
            }
            let ids = self.linked.entry(song.identity()).or_default();
            let at = ids.partition_point(|&other| other < id);
            ids.insert(at, id);
        }
        chart.set_broken(record.broken);
        drop(chart);
        record.song = Some(song);
        true
    }

    /// Replaced songs can still be active on the singing screen. A change
    /// on that old object must not affect a newer load of the same chart.
    pub fn set_broken(&mut self, song: &Song, broken: bool) {
        song.read().set_broken(broken);
        if let Some(ids) = self.linked.get(&song.identity()) {
            for id in ids {
                self.records[self.by_id[id]].broken = broken;
            }
        }
    }

    pub fn saved_songs(&self) -> Vec<types::SavedSong> {
        self.by_id
            .values()
            .map(|&i| {
                let record = &self.records[i];
                types::SavedSong {
                    id: record.id,
                    artist: record.artist.clone(),
                    title: record.title.clone(),
                    filename: record.filename.to_vec(),
                    broken: record.broken,
                    gap_ms: record.gap_ms,
                }
            })
            .collect()
    }

    pub fn identify(&self, song: &Song) -> Result<u32, &'static str> {
        self.linked
            .get(&song.identity())
            .and_then(|ids| ids.first().copied())
            .ok_or("SongItems::getSongId: Did not find an item matching to song!")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::empty_chart;

    #[test]
    fn scorebook_and_scanner_share_ids_without_borrowing_each_other() {
        let book = crate::scores::Book::new("unused");
        let scanner = book.song_index();
        let live = Song::new(empty_chart(7));
        std::thread::scope(|scope| {
            let chart = live.clone();
            scope.spawn(move || {
                let mut rows = scanner.write();
                rows.insert("Band".into(), "Title".into(), false, true, 3).unwrap();
                assert!(rows.attach(3, chart));
            });
        });
        let index = book.song_index();
        assert_eq!(index.identify(&live), Ok(3));
        assert!(!live.read().is_broken());
        index.set_broken(&live, true);
        assert!(live.read().is_broken());
        let saved = book.snapshot();
        assert_eq!(saved.songs[0].id, 3);
        assert!(saved.songs[0].broken);
    }

    #[test]
    fn attached_chart_keeps_the_lowest_live_id_across_replacements() {
        let mut catalog = Catalog::default();
        let shared = Song::new(empty_chart(1));
        let other = Song::new(empty_chart(2));
        for id in [29, 1, 15, 7, 0, u32::MAX] {
            catalog.insert("Band".into(), id.to_string(), false, true, id).unwrap();
            assert!(catalog.attach(id, shared.clone()));
            assert!(catalog.attach(id, shared.clone()));
        }
        assert_eq!(catalog.identify(&shared), Ok(0));
        catalog.set_broken(&shared, true);
        assert!(catalog.records().iter().all(|song| song.broken));
        for (old, next) in [(0, 1), (1, 7), (7, 15), (15, 29), (29, u32::MAX)] {
            assert!(catalog.attach(old, other.clone()));
            assert_eq!(catalog.identify(&shared), Ok(next));
            assert_eq!(catalog.identify(&other), Ok(0));
        }
        catalog.set_broken(&other, false);
        assert!(catalog.records().iter().all(|row| row.broken == (row.id == u32::MAX)));
        assert!(catalog.attach(u32::MAX, other));
        assert!(catalog.identify(&shared).is_err());
    }

    #[test]
    fn marking_a_replaced_selection_only_updates_the_detached_chart() {
        let index = SongIndex::default();
        let old = Song::new(empty_chart(1));
        let current = Song::new(empty_chart(2));
        let mut rows = index.write();
        rows.insert("Band".into(), "Title".into(), true, true, 7).unwrap();
        assert!(rows.attach(7, old.clone()));
        assert!(old.read().is_broken());
        assert!(rows.attach(7, current.clone()));
        drop(rows);
        index.set_broken(&old, false);
        assert!(!old.read().is_broken());
        assert!(current.read().is_broken());
        assert!(index.read().saved_songs()[0].broken);
        index.set_broken(&current, false);
        assert!(!current.read().is_broken());
        assert!(!index.read().saved_songs()[0].broken);
    }

    #[test]
    fn large_groups_preserve_the_first_match_and_unicode_visit_order() {
        let mut songs = Catalog::default();
        let mut chart = empty_chart(0);
        chart.collate(b"band", b"SS", b"");
        for i in 0..100 {
            songs
                .insert("Band".into(), format!("{i:02}"), false, true, i + 100)
                .unwrap();
        }
        let mut add = |id, title: &str| {
            songs.insert("Band".into(), title.into(), false, true, id).unwrap();
        };
        add(50, "ss");
        add(60, "ß");
        add(40, "SS");
        add(41, "é");
        add(30, "ø");
        let visit = std::cell::RefCell::new(Vec::new());
        let fold = |_: &[u8], title: &str| {
            visit.borrow_mut().push(title.to_string());
            Ok(title == "ß")
        };
        assert_eq!(songs.matching_id(&chart, fold).unwrap(), Some(40));
        assert_eq!(visit.take(), ["ø"]);
        songs.insert("Band".into(), "ß".into(), false, true, 35).unwrap();
        assert_eq!(songs.matching_id(&chart, fold).unwrap(), Some(35));
        assert_eq!(visit.take(), ["ø", "ß"]);
        chart.collate(b"band", "ß".as_bytes(), b"");
        assert_eq!(songs.matching_id(&chart, fold).unwrap(), Some(35));
        assert_eq!(visit.take(), ["ø"]);
    }

    #[test]
    fn exact_and_ascii_matches_do_not_need_the_locale() {
        let mut songs = Catalog::default();
        let mut chart = empty_chart(0);
        chart.collate(b"A__B", b"track", &[0xff]);
        for (id, artist, title) in [(7, "A__B", "track"), (1, "A__C", "track"), (3, "a__b", "TRACK")] {
            songs.insert(artist.into(), title.into(), false, true, id).unwrap();
        }
        let found = songs
            .matching_id(&chart, |_, _| panic!("unneeded ICU comparison"))
            .unwrap();
        assert_eq!(found, Some(3));
        chart.cache.artist_len = usize::MAX;
        assert!(songs.matching_id(&chart, |_, _| unreachable!()).is_err());
    }
}

#[test]
fn same_metadata_has_independent_scores_and_song_gaps_after_reverse_rescan() {
    use crate::{
        database::{
            decode,
            types::{Records, Score},
        },
        library::empty_chart,
    };
    let index = SongIndex::default();
    let make = |file: &[u8]| {
        let mut chart = empty_chart(0);
        chart.filename = crate::library::path(file).unwrap();
        chart.info.artist = "Band".into();
        chart.info.title = "Title".into();
        chart.collate(b"Band", b"Title", file);
        Song::new(chart)
    };
    // A legacy database has no way to distinguish the two paths. Only
    // the first chart should inherit its ID, scores and broken flag.
    let mut rows = index.write();
    rows.insert("Band".into(), "Title".into(), true, true, 12).unwrap();
    // Exercise the indexed metadata lookup as well as native filename bytes.
    for i in 0..35 {
        rows.insert("Band".into(), format!("T{i:04}"), false, false, 0).unwrap();
    }
    drop(rows);
    let first = make(b"/one & two/song.ini");
    #[cfg(unix)]
    let second = make(b"/other/\xff/song.ini");
    #[cfg(not(unix))]
    let second = make(b"/other/song.ini");
    for song in [&first, &second] {
        index.link(song.clone(), &Text).unwrap();
    }
    let id = index.identify(&second).unwrap();
    assert_ne!(id, 12);
    assert_eq!(index.identify(&first), Ok(12));
    assert!(first.read().is_broken());
    assert!(!second.read().is_broken());
    index.set_gap_ms(&first, -130);
    index.set_gap_ms(&second, 70);
    let saved = Records {
        songs: index
            .saved_songs()
            .into_iter()
            .filter(|row| row.id == 12 || row.id == id)
            .collect(),
        scores: vec![Score {
            song: 12,
            score: 8000,
            track: "vocals".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let loaded = decode(&saved.xml().unwrap()).unwrap();
    assert_eq!(loaded, saved);
    let restored = SongIndex::default();
    restored.restore(&loaded.songs, &Text).unwrap();
    let mut history = crate::scores::History::default();
    history.restore(loaded.scores).unwrap();
    for (song, expected, score, gap) in [(&second, id, 0, 70), (&first, 12, 8000, -130)] {
        let reloaded = make(song.read().filename_bytes());
        restored.link(reloaded.clone(), &Text).unwrap();
        assert_eq!(restored.identify(&reloaded), Ok(expected));
        assert_eq!(restored.gap_ms(&reloaded), gap);
        // A request queued before the scan still points at the previous object.
        restored.set_gap_ms(song, gap + 10);
        assert_eq!(restored.gap_ms(&reloaded), gap + 10);
        let panel_id = restored.lookup(&song.read(), &Text).unwrap().unwrap();
        assert_eq!(panel_id, expected);
        assert_eq!(history.top(panel_id, 0), score);
    }
    assert_eq!(restored.count(), 2);
}

#[test]
fn file_backed_songs_never_expand_the_legacy_matching_index() {
    let mut catalog = Catalog::default();
    let mut chart = crate::library::empty_chart(0);
    chart.info.artist = "Bånd".into();
    chart.info.title = "曲".into();
    chart.filename = "one.txt".into();
    chart.collate("Bånd".as_bytes(), "曲".as_bytes(), b"one.txt");
    catalog.link(Song::new(chart), &Text).unwrap();
    assert!(catalog.by_length.is_empty());
    let saved = catalog.saved_songs();
    let mut restored = Catalog::default();
    restored.restore(&saved, &Text).unwrap();
    assert!(restored.by_length.is_empty());
    assert_eq!(restored.saved_songs(), saved);
}
