//! Persistent song IDs. Collation and case comparisons use the same ICU
//! routines as the browser. The scan and scorebook share the index, but
//! no catalog row can escape the read guard on a live index.
mod date;
mod matching;
pub use date::format_date;
mod prefixes;
mod score;
use cxx::SharedPtr;
use ffi::{Chart, Text};
pub use prefixes::{Prefixes, prefixes};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "catalog")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/database.rs.h");
        #[namespace = "saved"]
        #[cxx_name = "Song"]
        type SavedSong = crate::database::ffi::Song;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
    }
    #[derive(Default)]
    struct Calendar {
        valid: bool,
        year: i32,
        month: i32,
        day: i32,
        hour: i32,
        minute: i32,
        second: i32,
        localized: String,
    }
    #[derive(Default)]
    struct Grouping {
        sizes: Vec<u8>,
        separator: String,
    }
    struct SongMatch {
        found: bool,
        id: u32,
    }
    // SAFETY: both resources outlive every chart and catalog operation.
    // The configuration is read through the registry lock. Each ICU
    // search owns its term and stays on the calling thread. Native
    // formatting returns owned text and never retains the format string.
    unsafe extern "C++" {
        include!("songloader.hh");
        include!("encodinghost.hh");
        type Text;
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        fn codecs(self: &Text) -> &Codecs;
        fn settings(self: &Text) -> &Registry;
        #[namespace = "encoding"]
        type Search = crate::encoding::ffi::Search;
        fn matcher(self: &Text) -> Result<UniquePtr<Search>>;
        fn grouping(self: &Text) -> Result<Grouping>;
        fn calendar(self: &Text, timestamp: i64, utc: bool, pattern: &str) -> Result<Calendar>;
    }
    struct Alphabet {
        lower: [u8; 256],
        space: [bool; 256],
    }
    extern "Rust" {
        fn format_date(locale: &Text, timestamp: i64, pattern: &str, utc: bool) -> Result<String>;
        #[derive(ExternType)]
        type SongIndex;
        fn song_index() -> Box<SongIndex>;
        fn count(self: &SongIndex) -> usize;
        fn saved_songs(self: &SongIndex) -> Vec<SavedSong>;
        fn set_broken(self: &SongIndex, song: &SharedPtr<Chart>, broken: bool);
        fn live(self: &SongIndex, id: u32) -> SharedPtr<Chart>;
        fn label(self: &SongIndex, id: u32) -> String;
        fn restore(self: &SongIndex, rows: &[SavedSong], text: &Text) -> Result<()>;
        fn add(
            self: &SongIndex,
            artist: &str,
            title: &str,
            broken: bool,
            has_id: bool,
            requested: u32,
            text: &Text,
        ) -> Result<u32>;
        fn lookup(self: &SongIndex, chart: &Chart, text: &Text) -> Result<SongMatch>;
        fn link(self: &SongIndex, song: SharedPtr<Chart>, text: &Text) -> Result<()>;
        fn identify(self: &SongIndex, song: &SharedPtr<Chart>) -> Result<u32>;
    }
}

pub struct Record {
    pub id: u32,
    pub artist: String,
    pub title: String,
    pub broken: bool,
    pub song: SharedPtr<Chart>,
}

#[derive(Clone, Default)]
pub struct SongIndex(Arc<RwLock<Catalog>>);

pub fn song_index() -> Box<SongIndex> {
    Box::default()
}

impl Text {
    pub(crate) fn with_keys<T>(
        &self,
        artist: &str,
        title: &str,
        use_keys: impl FnOnce(&[u8], &[u8]) -> Result<T, String>,
    ) -> Result<T, String> {
        cxx::let_cxx_string!(artist_key = "");
        cxx::let_cxx_string!(title_key = "");
        crate::encoding::sort_keys(
            self.codecs(),
            self.settings(),
            artist.as_bytes(),
            title.as_bytes(),
            artist_key.as_mut(),
            title_key.as_mut(),
        )
        .map_err(|error| error.to_string())?;
        use_keys(artist_key.as_bytes(), title_key.as_bytes())
    }

    fn equal(&self, key: &[u8], value: &str) -> Result<bool, cxx::Exception> {
        crate::encoding::case_equal(self.codecs(), key, value.as_bytes(), true)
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

    pub fn saved_songs(&self) -> Vec<ffi::SavedSong> {
        self.read().saved_songs()
    }

    pub fn restore(&self, rows: &[ffi::SavedSong], text: &Text) -> Result<(), String> {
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
        self.write()
            .add(artist, title, broken, has_id, requested, text)
    }

    pub fn lookup(&self, chart: &Chart, text: &Text) -> Result<ffi::SongMatch, String> {
        self.read().lookup(chart, text)
    }

    pub fn link(&self, song: SharedPtr<Chart>, text: &Text) -> Result<(), String> {
        self.write().link(song, text)
    }

    pub fn identify(&self, song: &SharedPtr<Chart>) -> Result<u32, &'static str> {
        self.read().identify(song)
    }

    pub fn set_broken(&self, song: &SharedPtr<Chart>, broken: bool) {
        self.write().set_broken(song, broken);
    }

    pub fn live(&self, id: u32) -> SharedPtr<Chart> {
        self.read()
            .find(id)
            .first()
            .map_or_else(SharedPtr::null, |row| row.song.clone())
    }

    pub fn label(&self, id: u32) -> String {
        let catalog = self.read();
        let Some(row) = catalog.find(id).first() else {
            return String::new();
        };
        match row.song.as_ref() {
            Some(chart) => format!("{} - {}", chart.info.artist, chart.info.title),
            None => format!("{} - {}", row.artist, row.title),
        }
    }
}

#[derive(Default)]
pub struct Catalog {
    records: Vec<Record>,
    by_id: BTreeMap<u32, usize>,
    by_length: HashMap<(usize, usize), matching::Group>,
    // The catalog retains a shared owner for each address. These keys are
    // used for identity only and are removed before the owner is dropped.
    linked: BTreeSet<(usize, u32)>,
}

pub fn new_catalog() -> Box<Catalog> {
    Box::default()
}

impl Catalog {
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

    pub fn find(&self, id: u32) -> &[Record] {
        self.by_id
            .get(&id)
            .map_or(&[], |&index| std::slice::from_ref(&self.records[index]))
    }

    pub fn restore(&mut self, rows: &[ffi::SavedSong], text: &Text) -> Result<(), String> {
        self.records.reserve(rows.len());
        for row in rows {
            self.add(&row.artist, &row.title, row.broken, true, row.id, text)?;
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
        text.with_keys(artist, title, |artist, title| {
            let field = |key: &[u8]| {
                std::str::from_utf8(key)
                    .map(str::to_owned)
                    .map_err(|_| "data for rust::String is not utf-8")
            };
            self.insert(field(artist)?, field(title)?, broken, has_id, requested)
                .map_err(String::from)
        })
    }

    fn matching_id(
        &self,
        chart: &Chart,
        unicode_equal: impl Fn(&[u8], &str) -> Result<bool, cxx::Exception>,
    ) -> Result<Option<u32>, String> {
        let keys = &chart.cache;
        let artist = keys
            .by_artist()
            .get(..keys.artist_len)
            .ok_or("Invalid artist key")?;
        let title = keys
            .by_title()
            .get(..keys.title_len)
            .ok_or("Invalid title key")?;
        let equal = |key: &[u8], value: &str| {
            if key == value.as_bytes() {
                Ok(true)
            } else if key.is_ascii() && value.is_ascii() {
                Ok(key.eq_ignore_ascii_case(value.as_bytes()))
            } else {
                unicode_equal(key, value).map_err(|e| e.to_string())
            }
        };
        let Some(group) = self.by_length.get(&(artist.len(), title.len())) else {
            return Ok(None);
        };
        let (candidates, ascii) = group.lookup(artist, title);
        for &index in candidates {
            let record = &self.records[index];
            if ascii.is_some_and(|id| id < record.id) {
                break;
            }
            if equal(artist, &record.artist)? && equal(title, &record.title)? {
                return Ok(Some(record.id));
            }
        }
        Ok(ascii)
    }

    pub fn lookup(&self, chart: &Chart, text: &Text) -> Result<ffi::SongMatch, String> {
        let id = self.matching_id(chart, |key, value| text.equal(key, value))?;
        Ok(ffi::SongMatch {
            found: id.is_some(),
            id: id.unwrap_or_default(),
        })
    }

    /// Attach the live chart and restore its flag under the same write lock.
    pub fn link(&mut self, song: SharedPtr<Chart>, text: &Text) -> Result<(), String> {
        let chart = song.as_ref().ok_or("Cannot link a null song")?;
        let id = match self.matching_id(chart, |key, value| text.equal(key, value))? {
            Some(id) => id,
            None => self.add(&chart.info.artist, &chart.info.title, false, false, 0, text)?,
        };
        if !self.attach(id, song) {
            return Err("Failed to link song".into());
        }
        Ok(())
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
        let id = if has_id && !self.by_id.contains_key(&requested) {
            requested
        } else {
            self.next_id()?
        };
        let index = self.records.len();
        let lengths = (artist.len(), title.len());
        self.by_id.insert(id, index);
        self.records.push(Record {
            id,
            artist,
            title,
            broken,
            song: SharedPtr::null(),
        });
        self.by_length
            .entry(lengths)
            .or_default()
            .insert(&self.records, index);
        Ok(id)
    }

    pub fn attach(&mut self, id: u32, song: SharedPtr<Chart>) -> bool {
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        if song.is_null() {
            return false;
        }
        let record = &mut self.records[index];
        self.linked.remove(&(record.song.as_ptr() as usize, id));
        self.linked.insert((song.as_ptr() as usize, id));
        song.set_broken(record.broken);
        record.song = song;
        true
    }

    /// Replaced songs can still be active on the singing screen. A change
    /// on that old object must not affect a newer load of the same chart.
    pub fn set_broken(&mut self, song: &SharedPtr<Chart>, broken: bool) {
        let Some(chart) = song.as_ref() else { return };
        chart.set_broken(broken);
        let address = song.as_ptr() as usize;
        for &(_, id) in self.linked.range((address, 0)..=(address, u32::MAX)) {
            self.records[self.by_id[&id]].broken = broken;
        }
    }

    pub fn saved_songs(&self) -> Vec<ffi::SavedSong> {
        self.by_id
            .values()
            .map(|&i| {
                let record = &self.records[i];
                ffi::SavedSong {
                    id: record.id,
                    artist: record.artist.clone(),
                    title: record.title.clone(),
                    broken: record.broken,
                }
            })
            .collect()
    }

    pub fn identify(&self, song: &SharedPtr<Chart>) -> Result<u32, &'static str> {
        let address = song.as_ptr() as usize;
        self.linked
            .range((address, 0)..=(address, u32::MAX))
            .next()
            .map(|&(_, id)| id)
            .ok_or("SongItems::getSongId: Did not find an item matching to song!")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::empty_chart;

    #[test]
    fn scorebook_and_scanner_share_ids_without_borrowing_each_other() {
        let book = crate::scores::book(b"unused");
        let scanner = book.song_index();
        let live = SharedPtr::new(empty_chart(7));
        std::thread::scope(|scope| {
            let chart = live.clone();
            scope.spawn(move || {
                let mut rows = scanner.write();
                rows.insert("Band".into(), "Title".into(), false, true, 3)
                    .unwrap();
                assert!(rows.attach(3, chart));
            });
        });
        let index = book.song_index();
        assert_eq!(index.identify(&live), Ok(3));
        assert!(!live.is_broken());
        index.set_broken(&live, true);
        assert!(live.is_broken());
        let saved = book.snapshot();
        assert_eq!(saved.songs[0].id, 3);
        assert!(saved.songs[0].broken);
    }

    #[test]
    fn marking_a_replaced_selection_only_updates_the_detached_chart() {
        let index = SongIndex::default();
        let old = SharedPtr::new(empty_chart(1));
        let current = SharedPtr::new(empty_chart(2));
        let mut rows = index.write();
        rows.insert("Band".into(), "Title".into(), true, true, 7)
            .unwrap();
        assert!(rows.attach(7, old.clone()));
        assert!(old.is_broken());
        assert!(rows.attach(7, current.clone()));
        drop(rows);
        index.set_broken(&old, false);
        assert!(!old.is_broken());
        assert!(current.is_broken());
        assert!(index.read().saved_songs()[0].broken);
        index.set_broken(&current, false);
        assert!(!current.is_broken());
        assert!(!index.read().saved_songs()[0].broken);
    }

    #[test]
    fn large_groups_preserve_the_first_match_and_unicode_visit_order() {
        let mut songs = new_catalog();
        let mut chart = empty_chart(0);
        chart.collate(b"band", b"SS", b"");
        for i in 0..100 {
            songs
                .insert("Band".into(), format!("{i:02}"), false, true, i + 100)
                .unwrap();
        }
        let mut add = |id, title: &str| {
            songs
                .insert("Band".into(), title.into(), false, true, id)
                .unwrap();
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
        songs
            .insert("Band".into(), "ß".into(), false, true, 35)
            .unwrap();
        assert_eq!(songs.matching_id(&chart, fold).unwrap(), Some(35));
        assert_eq!(visit.take(), ["ø", "ß"]);
        chart.collate(b"band", "ß".as_bytes(), b"");
        assert_eq!(songs.matching_id(&chart, fold).unwrap(), Some(35));
        assert_eq!(visit.take(), ["ø"]);
    }

    #[test]
    fn exact_and_ascii_matches_do_not_need_the_locale() {
        let mut songs = new_catalog();
        let mut chart = empty_chart(0);
        chart.collate(b"A__B", b"track", &[0xff]);
        for (id, artist, title) in [
            (7, "A__B", "track"),
            (1, "A__C", "track"),
            (3, "a__b", "TRACK"),
        ] {
            songs
                .insert(artist.into(), title.into(), false, true, id)
                .unwrap();
        }
        let found = songs
            .matching_id(&chart, |_, _| panic!("unneeded ICU comparison"))
            .unwrap();
        assert_eq!(found, Some(3));
        chart.cache.artist_len = usize::MAX;
        assert!(songs.matching_id(&chart, |_, _| unreachable!()).is_err());
    }
}
