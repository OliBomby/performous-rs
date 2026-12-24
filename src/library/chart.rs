//! Live chart data and the compact metadata retained between plays.
use super::types::{Chart, ExportSong, Format, Header, LoadStatus};
use crate::{charts, guitar};
use std::str::{self, Utf8Error};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The song list and the stage can refer to the same chart. Rebuilding
/// sort keys needs exclusive access, while the catalog can flag a shared
/// chart without locking its note data.
#[derive(Default)]
pub struct ChartCache {
    pub(super) media_fingerprint: u64,
    search_folder: std::sync::OnceLock<Box<[u8]>>,
    bytes: Vec<u8>,
    pub(crate) artist_len: usize,
    pub(crate) title_len: usize,
    broken: AtomicBool,
    duration: AtomicU64,
}

impl Chart {
    // Resolve links and the installation-relative spelling once per header.
    // Keep metadata live, since loading notes can change the searchable fields.
    pub(crate) fn search_folder(
        &self,
        paths: &mut crate::assets::LogPaths,
    ) -> std::io::Result<&[u8]> {
        if let Some(folder) = self.cache.search_folder.get() {
            return Ok(folder);
        }
        let label = paths.label(self.folder_bytes())?;
        Ok(self
            .cache
            .search_folder
            .get_or_init(|| label.into_owned().into_boxed_slice()))
    }

    // A playlist, the picker and a playing song can share this chart.
    // The backing track length publishes no other data. Keep the original
    // floating-point bits, including NaNs from older caches.
    pub fn cached_duration(&self) -> f64 {
        f64::from_bits(self.cache.duration.load(Ordering::Relaxed))
    }

    pub fn set_cached_duration(&self, seconds: f64) {
        self.cache
            .duration
            .store(seconds.to_bits(), Ordering::Relaxed);
    }

    pub fn needs_preview_duration(&self) -> bool {
        self.timeline.preview.is_nan() && self.format != Format::Ini && self.cached_duration() < 1.
    }

    pub fn is_broken(&self) -> bool {
        self.cache.broken.load(Ordering::Relaxed)
    }

    pub fn set_broken(&self, broken: bool) {
        self.cache.broken.store(broken, Ordering::Relaxed);
    }
}

pub fn empty_chart(random_index: i32) -> Chart {
    Chart {
        folder: Default::default(),
        filename: Default::default(),
        cache: Box::default(),
        status: LoadStatus::Unloaded,
        format: Format::Unknown,
        random_index,
        mtime: 0,
        has_bre: false,
        warnings: String::new(),
        info: Default::default(),
        music: Default::default(),
        cover: Default::default(),
        background: Default::default(),
        video: Default::default(),
        midi: Default::default(),
        timeline: charts::timeline(),
        vocals: charts::vocal_parts(0),
        band: Default::default(),
        dance: Default::default(),
    }
}

impl Header {
    pub(crate) fn restore_chart(
        &self,
        random_index: i32,
        locale: &super::types::ChartText,
    ) -> Result<Chart, String> {
        let mut chart = self.restore(random_index);
        // Cached keys can belong to a different language or ignore list.
        chart.refresh_keys(locale)?;
        Ok(chart)
    }

    pub fn restore(&self, random_index: i32) -> Chart {
        let mut timeline = charts::timeline();
        timeline.preview = self.preview_start;
        if self.has_bpm {
            timeline.cached_bpm(self.bpm);
        }
        Chart {
            folder: self.folder.as_str().into(),
            filename: self.filename.as_str().into(),
            cache: Box::new(ChartCache {
                duration: AtomicU64::new(self.duration.to_bits()),
                media_fingerprint: self.media_fingerprint,
                ..Default::default()
            }),
            status: self.status.into(),
            // The picker needs the INI preview policy before reading notes.
            format: if std::path::Path::new(&self.filename)
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("song.ini"))
            {
                Format::Ini
            } else {
                Format::Unknown
            },
            random_index,
            mtime: self.mtime,
            has_bre: false,
            warnings: String::new(),
            info: self.info.clone(),
            music: super::types::Music::restore(&self.music),
            cover: super::types::Name {
                bytes: self.cover.as_bytes().into(),
            },
            background: super::types::Name {
                bytes: self.background.as_bytes().into(),
            },
            video: super::types::Name {
                bytes: self.video.as_bytes().into(),
            },
            midi: super::types::Name {
                bytes: self.midi.as_bytes().into(),
            },
            timeline,
            vocals: charts::vocal_parts(self.vocals),
            band: guitar::cached_band(self.keyboard, self.drums, self.guitars),
            dance: if self.dance {
                charts::cached_dance()
            } else {
                Default::default()
            },
        }
    }
}

impl Chart {
    // Use the exact native spelling at byte-oriented cache and collation boundaries.
    // Path equality alone would collapse spellings such as "a/./b" and "a/b".
    pub(crate) fn filename_bytes(&self) -> &[u8] {
        self.filename.as_os_str().as_encoded_bytes()
    }

    pub(crate) fn folder_bytes(&self) -> &[u8] {
        self.folder.as_os_str().as_encoded_bytes()
    }

    pub(crate) fn has_controllers(&self) -> bool {
        !self.dance.tracks.is_empty() || !self.band.parts.is_empty()
    }

    pub fn detect(&mut self, raw: &[u8], text: &str) -> Result<Format, &'static str> {
        self.format = charts::format(raw, text)?;
        Ok(self.format)
    }

    pub fn finish_header(&mut self) {
        if self.status != LoadStatus::ParserError {
            self.status = LoadStatus::Header;
        }
    }

    pub fn add_warning(&mut self, message: &str) {
        if !self.warnings.is_empty() {
            self.warnings.push('\n');
        }
        self.warnings.push_str(message);
    }

    pub(super) fn refresh_keys(&mut self, host: &super::types::ChartText) -> Result<(), String> {
        let keys = host.keys(&self.info.artist, &self.info.title)?;
        let filename = crate::assets::narrow_bytes(self.filename.as_os_str().as_encoded_bytes())
            .map_err(|e| e.to_string())?;
        self.cache.rebuild(&keys.artist, &keys.title, &filename);
        Ok(())
    }

    pub fn collate(&mut self, artist: &[u8], title: &[u8], filename: &[u8]) {
        self.cache.rebuild(artist, title, filename);
    }
}

impl ChartCache {
    // The two sort keys always have the same byte length, even when a
    // name contains "__" or a native filename is not valid UTF-8.
    fn rebuild(&mut self, artist: &[u8], title: &[u8], filename: &[u8]) {
        self.bytes.clear();
        self.bytes
            .reserve_exact(2 * (artist.len() + title.len() + filename.len() + 4));
        for (first, second) in [(artist, title), (title, artist)] {
            self.bytes.extend_from_slice(first);
            self.bytes.extend_from_slice(b"__");
            self.bytes.extend_from_slice(second);
            self.bytes.extend_from_slice(b"__");
            self.bytes.extend_from_slice(filename);
        }
        self.artist_len = artist.len();
        self.title_len = title.len();
    }

    pub fn by_artist(&self) -> &[u8] {
        &self.bytes[..self.bytes.len() / 2]
    }

    pub fn by_title(&self) -> &[u8] {
        &self.bytes[self.bytes.len() / 2..]
    }
}

impl Chart {
    pub fn export_row(&self) -> Result<ExportSong, Utf8Error> {
        Ok(ExportSong {
            artist_key: str::from_utf8(self.cache.by_artist())?.into(),
            title_key: str::from_utf8(self.cache.by_title())?.into(),
            artist: self.info.artist.clone(),
            title: self.info.title.clone(),
            cover: self.cover.bytes.clone(),
        })
    }

    pub fn cache_header(&self) -> Result<Header, Utf8Error> {
        let update = self.cache_update()?;
        Ok(update(Header {
            folder: str::from_utf8(self.folder_bytes())?.into(),
            filename: str::from_utf8(self.filename_bytes())?.into(),
            info: self.info.clone(),
            music: self.music.cache_slots()?,
            media_fingerprint: self.cache.media_fingerprint,
            cover: str::from_utf8(&self.cover.bytes)?.into(),
            background: str::from_utf8(&self.background.bytes)?.into(),
            video: str::from_utf8(&self.video.bytes)?.into(),
            midi: str::from_utf8(&self.midi.bytes)?.into(),
            ..Default::default()
        }))
    }

    /// Snapshot derived fields before publishing the chart. The returned
    /// update owns its keys and can be applied to the original cache row
    /// after the browser has taken ownership of the live song.
    pub(super) fn cache_update(&self) -> Result<impl FnOnce(Header) -> Header + use<>, Utf8Error> {
        let by_artist = str::from_utf8(self.cache.by_artist())?.to_owned();
        let by_title = str::from_utf8(self.cache.by_title())?.to_owned();
        let artist_only = by_artist
            .get(..self.cache.artist_len)
            .unwrap_or_default()
            .into();
        let title_only = by_title
            .get(..self.cache.title_len)
            .unwrap_or_default()
            .into();
        let tempo = self.timeline.tempos.first().map(|first| 15. / first.step);
        let preview_start = self.timeline.preview;
        let vocals = self.vocals.tracks.len();
        let keyboard = self.band.has("Keyboard");
        let drums = self.band.has("Drums");
        let guitars = self.band.has_guitars();
        let dance = !self.dance.tracks.is_empty();
        let status = self.status.into();
        let mtime = self.mtime;
        Ok(move |header| Header {
            by_artist,
            by_title,
            artist_only,
            title_only,
            preview_start,
            vocals,
            keyboard,
            drums,
            guitars,
            dance,
            status,
            mtime,
            has_bpm: tempo.is_some(),
            bpm: tempo.unwrap_or_default(),
            // Probed playback duration is never part of a newly written cache.
            duration: 0.,
            ..header
        })
    }

    pub fn drop_notes(&mut self) {
        self.vocals.drop_notes();
        self.band.drop_notes();
        self.dance.drop_steps();
        self.warnings.clear();
        self.status = LoadStatus::Header;
    }
}

#[cfg(test)]
mod sources {
    use super::*;
    #[test]
    fn header_round_trip_preserves_the_original_folder_and_filename() {
        let mut chart = empty_chart(12);
        let folder = "Música/星/../星".as_bytes();
        let file = "Música/星/../星/歌.txt".as_bytes();
        chart.folder = crate::library::path(folder).unwrap();
        chart.filename = crate::library::path(file).unwrap();
        let restored = chart.cache_header().unwrap().restore(19);
        assert_eq!(restored.folder_bytes(), folder);
        assert_eq!(restored.filename_bytes(), file);
        assert_eq!(restored.random_index, 19);
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_sources_are_playable_but_omitted_from_json() {
        let mut chart = empty_chart(0);
        chart.folder = "root".into();
        chart.filename = crate::library::path(b"root/\xff.txt").unwrap();
        assert!(chart.cache_header().is_err());
        assert_eq!(chart.filename_bytes(), b"root/\xff.txt");
        chart.folder = crate::library::path(b"\xfe").unwrap();
        chart.filename = "root.txt".into();
        assert!(chart.cache_header().is_err());
    }
}

#[test]
fn rebuilding_sort_keys_reuses_storage_without_resetting_the_live_flag() {
    let mut chart = empty_chart(12);
    chart.collate(b"longer artist", b"song title", b"folder/notes.mid");
    chart.set_broken(true);
    let allocation = chart.cache.bytes.as_ptr();
    chart.collate(b"X", b"Y", b"path");
    assert_eq!(allocation, chart.cache.bytes.as_ptr());
    assert_eq!(chart.cache.by_artist(), b"X__Y__path");
    assert_eq!(chart.cache.by_title(), b"Y__X__path");
    assert!(chart.is_broken());
}
