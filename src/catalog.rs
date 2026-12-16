//! Persistent song IDs. Collation and case comparisons use the same ICU
//! routines as the browser. The scan and scorebook share the index, but
//! no catalog row can escape the read guard on a live index.
mod date;
mod matching;
pub(crate) use date::DateColumn;
pub use date::format_date;
mod prefixes;
mod score;
use crate::library::Song;
use crate::library::ffi::Chart;
use ffi::Text;
pub use prefixes::{Prefixes, prefixes};
pub(crate) use score::NUMBERS;
use smallvec::SmallVec;
use std::collections::{BTreeMap, HashMap, hash_map::Entry};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "catalog")]
mod native {
    #[cfg(feature = "native-tests")]
    extern "C++" {
        include!("performous-core/src/database.rs.h");
        #[namespace = "saved"]
        #[cxx_name = "Song"]
        type SavedSong = crate::database::ffi::Song;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Song = crate::library::Song;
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
        weekday: i32,
        yearday: i32,
        offset: i32,
        zone: String,
    }
    // SAFETY: both resources outlive every chart and catalog operation.
    // The configuration is read through the registry lock. Each ICU
    // search owns its term and stays on the calling thread.
    unsafe extern "C++" {
        include!("songloader.hh");
        include!("encodinghost.hh");
        type Text;
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        fn codecs(self: &Text) -> &Codecs;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        fn settings(self: &Text) -> &Registry;
        #[namespace = "encoding"]
        type Search = crate::encoding::ffi::Search;
        fn matcher(self: &Text) -> Result<UniquePtr<Search>>;
        fn calendar(timestamp: i64, utc: bool, zone: bool) -> Result<Calendar>;
    }
    // SAFETY: chartLocale returns the process-wide stateless adapter.
    // The scanner owns the ICU clone until all export keys are complete.
    #[namespace = "library"]
    unsafe extern "C++" {
        type ChartText;
        fn set_strength(self: &ChartText, case_sensitive: bool) -> Result<()>;
        fn locale(self: &ChartText) -> &Text;
        fn language(self: &ChartText) -> Result<String>;

        #[namespace = ""]
        #[cxx_name = "chartLocale"]
        fn chart_locale() -> Result<&'static ChartText>;
        type ArtistCollator;
        fn copy_collator() -> Result<UniquePtr<ArtistCollator>>;
        fn artist_key(self: &ArtistCollator, text: &str, bytes: &mut [u8]) -> Result<i32>;
    }
    #[cfg(feature = "native-tests")]
    extern "Rust" {
        #[derive(ExternType)]
        type SongIndex;
        fn format_date(timestamp: i64, pattern: &str, utc: bool) -> Result<String>;
        fn song_index() -> Box<SongIndex>;
        fn count(self: &SongIndex) -> usize;
        fn saved_songs(self: &SongIndex) -> Vec<SavedSong>;
        fn set_broken(self: &SongIndex, song: &Song, broken: bool);
        #[cxx_name = "live"]
        fn live_copy(self: &SongIndex, id: u32) -> Box<Song>;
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
        #[cxx_name = "link"]
        fn link_copy(self: &SongIndex, song: &Song, text: &Text) -> Result<()>;
        fn identify(self: &SongIndex, song: &Song) -> Result<u32>;
    }
}

pub mod ffi {
    pub use super::native::*;
    #[cfg(not(feature = "native-tests"))]
    pub use crate::database::ffi::Song as SavedSong;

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
    pub song: Song,
}

#[derive(Clone, Default)]
pub struct SongIndex(Arc<RwLock<Catalog>>);

pub fn song_index() -> Box<SongIndex> {
    Box::default()
}

impl Text {
    #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
    pub(crate) fn settings(&self) -> &'static crate::settings::Registry {
        crate::settings::desktop_settings()
    }

    pub(crate) fn keys<'a>(
        &self,
        artist: &'a str,
        title: &'a str,
    ) -> Result<crate::encoding::Keys<'a>, String> {
        crate::encoding::sort_keys(
            self.codecs(),
            self.settings(),
            artist.as_bytes(),
            title.as_bytes(),
        )
        .map_err(|error| error.to_string())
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

    pub fn lookup(&self, chart: &Chart, text: &Text) -> Result<Option<u32>, String> {
        self.read()
            .matching_id(chart, |key, value| text.equal(key, value))
    }

    pub fn link(&self, song: Song, text: &Text) -> Result<(), String> {
        self.write().link(song, text)
    }

    pub fn identify(&self, song: &Song) -> Result<u32, &'static str> {
        self.read().identify(song)
    }

    pub fn set_broken(&self, song: &Song, broken: bool) {
        self.write().set_broken(song, broken);
    }

    #[cfg(feature = "native-tests")]
    fn link_copy(&self, song: &Song, text: &Text) -> Result<(), String> {
        self.link(song.clone(), text)
    }

    #[cfg(feature = "native-tests")]
    fn live_copy(&self, id: u32) -> Box<Song> {
        Box::new(self.live(id))
    }

    pub fn live(&self, id: u32) -> Song {
        self.read()
            .find(id)
            .first()
            .map_or_else(Song::default, |row| row.song.clone())
    }

    pub fn label(&self, id: u32) -> String {
        let catalog = self.read();
        let Some(row) = catalog.find(id).first() else {
            return String::new();
        };
        match row.song.read() {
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
    // A live chart normally has one ID. Duplicate links must report
    // the lowest ID and update every record when marked broken.
    linked: HashMap<usize, SmallVec<[u32; 2]>>,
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
        let keys = text.keys(artist, title)?;
        let field = |key: std::borrow::Cow<'_, [u8]>| {
            String::from_utf8(key.into_owned()).map_err(|_| "data for rust::String is not utf-8")
        };
        self.insert(
            field(keys.artist)?,
            field(keys.title)?,
            broken,
            has_id,
            requested,
        )
        .map_err(String::from)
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

    /// Attach the live chart and restore its flag under the same write lock.
    pub fn link(&mut self, song: Song, text: &Text) -> Result<(), String> {
        let chart = song.read().ok_or("Cannot link a null song")?;
        let id = match self.matching_id(&chart, |key, value| text.equal(key, value))? {
            Some(id) => id,
            None => self.add(&chart.info.artist, &chart.info.title, false, false, 0, text)?,
        };
        drop(chart);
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
            song: Song::default(),
        });
        self.by_length
            .entry(lengths)
            .or_default()
            .insert(&self.records, index);
        Ok(id)
    }

    pub fn attach(&mut self, id: u32, song: Song) -> bool {
        let Some(&index) = self.by_id.get(&id) else {
            return false;
        };
        let Some(chart) = song.read() else {
            return false;
        };
        let record = &mut self.records[index];
        if !record.song.same(&song) {
            if !record.song.is_null()
                && let Entry::Occupied(mut entry) = self.linked.entry(record.song.identity())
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
        record.song = song;
        true
    }

    /// Replaced songs can still be active on the singing screen. A change
    /// on that old object must not affect a newer load of the same chart.
    pub fn set_broken(&mut self, song: &Song, broken: bool) {
        let Some(chart) = song.read() else { return };
        chart.set_broken(broken);
        if let Some(ids) = self.linked.get(&song.identity()) {
            for id in ids {
                self.records[self.by_id[id]].broken = broken;
            }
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
        let book = crate::scores::book(b"unused");
        let scanner = book.song_index();
        let live = Song::new(empty_chart(7));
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
        assert!(!live.read().unwrap().is_broken());
        index.set_broken(&live, true);
        assert!(live.read().unwrap().is_broken());
        let saved = book.snapshot();
        assert_eq!(saved.songs[0].id, 3);
        assert!(saved.songs[0].broken);
    }

    #[test]
    fn attached_chart_keeps_the_lowest_live_id_across_replacements() {
        let mut catalog = new_catalog();
        let shared = Song::new(empty_chart(1));
        let other = Song::new(empty_chart(2));
        for id in [29, 1, 15, 7, 0, u32::MAX] {
            catalog
                .insert("Band".into(), id.to_string(), false, true, id)
                .unwrap();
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
        assert!(
            catalog
                .records()
                .iter()
                .all(|row| row.broken == (row.id == u32::MAX))
        );
        assert!(catalog.attach(u32::MAX, other));
        assert!(catalog.identify(&shared).is_err());
    }

    #[test]
    fn marking_a_replaced_selection_only_updates_the_detached_chart() {
        let index = SongIndex::default();
        let old = Song::new(empty_chart(1));
        let current = Song::new(empty_chart(2));
        let mut rows = index.write();
        rows.insert("Band".into(), "Title".into(), true, true, 7)
            .unwrap();
        assert!(rows.attach(7, old.clone()));
        assert!(old.read().unwrap().is_broken());
        assert!(rows.attach(7, current.clone()));
        drop(rows);
        index.set_broken(&old, false);
        assert!(!old.read().unwrap().is_broken());
        assert!(current.read().unwrap().is_broken());
        assert!(index.read().saved_songs()[0].broken);
        index.set_broken(&current, false);
        assert!(!current.read().unwrap().is_broken());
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
