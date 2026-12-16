//! Discovery and header caching for the song library.
use crate::guitar::ffi::Part;
mod cache;
mod file_clock;
pub(crate) use file_clock::sort_time;
mod chart;
mod song;
pub use song::{ChartRead, Live, Song};
#[cfg(feature = "native-tests")]
use song::{WeakSong, share_chart};
mod import;
mod loader;
mod worker;
use store::BrowserGuard;
pub(crate) use worker::{Loader, loader};
mod parser;
pub use chart::{ChartCache, empty_chart};
mod diagnostics;
pub use diagnostics::Adjustment;
mod directory;
mod export;
pub use directory::{Directory, FolderRow, directory};
pub use export::{export_ordered, export_songs};
mod media;
mod scan;
mod store;
pub use cache::{read_cache, save_cache};
pub use media::discover;
pub use scan::{Entry, Event, Scan, folders, scan};
pub(crate) use scan::{native_path, path};
pub use store::{Cached, Progress, Refresh, Reload, Store, progress, refresh, store};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "library")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/assets.rs.h");
        #[namespace = "assets"]
        type Name = crate::assets::ffi::Name;
        include!("performous-core/src/charts.rs.h");
        #[namespace = "charts"]
        type Format = crate::charts::ffi::Format;
        #[namespace = "charts"]
        type SongInfo = crate::charts::ffi::SongInfo;
        #[namespace = "charts"]
        type Timeline = crate::charts::ffi::Timeline;
        #[namespace = "charts"]
        type VocalParts = crate::charts::ffi::VocalParts;
        #[namespace = "charts"]
        type DanceTracks = crate::charts::ffi::DanceTracks;
    }
    // SAFETY: chartLocale returns the process-wide stateless adapter.
    // The scanner owns the ICU clone until all export keys are complete.
    unsafe extern "C++" {
        include!("songloader.hh");
        type ChartText;
        #[namespace = "catalog"]
        type Text = crate::catalog::ffi::Text;
        fn locale(self: &ChartText) -> &Text;
        fn together(self: &ChartText) -> Result<String>;
        fn language(self: &ChartText) -> Result<String>;

        #[namespace = ""]
        #[cxx_name = "chartLocale"]
        fn chart_locale() -> Result<&'static ChartText>;
        type ArtistCollator;
        fn copy_collator() -> Result<UniquePtr<ArtistCollator>>;
        fn artist_key(self: &ArtistCollator, text: &str, bytes: &mut [u8]) -> Result<i32>;
    }

    #[derive(Debug, Default)]
    struct ExportSong {
        artist_key: String,
        title_key: String,
        artist: String,
        title: String,
        cover: Vec<u8>,
    }
    #[derive(Debug)]
    struct CoverError {
        index: usize,
        message: String,
    }
    #[repr(u8)]
    enum LoadPass {
        Header,
        Parse,
        Notes,
        Reload,
    }
    #[repr(i32)]
    #[derive(Debug, PartialEq, Eq)]
    enum LoadStatus {
        ParserError = -1,
        Unloaded = 0,
        Header = 1,
        Full = 2,
    }
    // The chart owns one vector. Frets and note spans stay opaque to C++.
    #[derive(Clone, Default)]
    struct Band {
        parts: Vec<Part>,
    }

    struct Chart {
        folder: Vec<u8>,
        filename: Vec<u8>,
        cache: Box<ChartCache>,
        status: LoadStatus,
        format: Format,
        random_index: i32,
        mtime: i64,
        has_bre: bool,
        warnings: String,
        info: SongInfo,
        music: Music,
        cover: Name,
        background: Name,
        video: Name,
        midi: Name,
        timeline: Timeline,
        vocals: VocalParts,
        band: Band,
        dance: DanceTracks,
    }

    #[derive(Default, Debug, Clone)]
    struct Header {
        info: SongInfo,
        folder: String,
        filename: String,
        cover: String,
        background: String,
        midi: String,
        video: String,
        preview_start: f64,
        duration: f64,
        music: [String; 14],
        has_bpm: bool,
        bpm: f64,
        vocals: usize,
        keyboard: bool,
        drums: bool,
        dance: bool,
        guitars: bool,
        status: i32,
        by_title: String,
        title_only: String,
        by_artist: String,
        artist_only: String,
        mtime: i64,
    }

    #[derive(Default)]
    struct Cache {
        songs: Vec<Header>,
        skipped: usize,
    }

    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum FolderAction {
        Show,
        Hide,
        Add,
        Remove,
        Parent,
        Child,
        Refresh,
    }

    struct Folder {
        name: Vec<u8>,
    }

    #[derive(Debug, Clone)]
    struct Stem {
        name: String,
        file: Vec<u8>,
    }
    #[derive(Default, Debug, Clone)]
    struct Music {
        stems: Vec<Stem>,
    }
    struct MediaPath<'a> {
        bytes: &'a [u8],
    }
    struct Asset {
        slot: usize,
        file: Vec<u8>,
    }
    #[derive(Default)]
    struct Discovery {
        scanned: bool,
        found: Vec<Asset>,
        missing: Vec<Asset>,
    }

    struct Source {
        format: Format,
        bytes: Vec<u8>,
    }
    #[derive(Default)]
    struct ParseReport {
        platform_error: bool,
        line: u32,
        warn: bool,
    }

    impl Box<Song> {}
    extern "Rust" {

        type ChartCache;
        #[derive(ExternType)]
        type Song;
        #[derive(ExternType)]
        type Live;
        fn song(self: &Live) -> &Song;
        fn is_null(self: &Song) -> bool;
        #[cfg(feature = "native-tests")]
        fn same(self: &Song, other: &Song) -> bool;
        #[cfg(feature = "native-tests")]
        fn share_chart(chart: Chart) -> Box<Song>;
        #[cfg(feature = "native-tests")]
        fn draft(self: &mut Song) -> &mut Chart;
        #[cfg(feature = "native-tests")]
        fn is_broken(self: &Song) -> bool;
        #[cfg(feature = "native-tests")]
        fn title(self: &Song) -> String;
        #[cfg(feature = "native-tests")]
        type WeakSong;
        #[cfg(feature = "native-tests")]
        fn weak(self: &Song) -> Box<WeakSong>;
        #[cfg(feature = "native-tests")]
        fn expired(self: &WeakSong) -> bool;
        #[cfg(feature = "native-tests")]
        fn matches(self: &WeakSong, song: &Song) -> bool;
        type Part;
        fn is_broken(self: &Chart) -> bool;
        fn set_source(self: &mut Chart, folder: &[u8], filename: &[u8]);
        fn read_source(
            self: &mut Chart,
            host: &ChartText,
            report: &mut ParseReport,
        ) -> Result<Source>;
        fn load_song(
            self: &mut Chart,
            host: &ChartText,
            pass: LoadPass,
            ignore: bool,
        ) -> Result<()>;
        fn parse_song(
            self: &mut Chart,
            host: &ChartText,
            format: Format,
            bytes: &[u8],
            report: &mut ParseReport,
        ) -> Result<()>;
        fn cached_duration(self: &Chart) -> f64;
        fn set_cached_duration(self: &Chart, seconds: f64);
        fn duration_seconds(self: &Chart) -> f64;
        fn has_controllers(self: &Chart) -> bool;
        fn preview_background(self: &Chart) -> &[u8];
        fn backing_audio(self: &Music) -> &[u8];
        fn set_track(self: &mut Music, name: &str, file: &[u8]);
        fn empty_chart(random_index: i32) -> Chart;
        fn restore_chart(self: &Header, random_index: i32, locale: &ChartText) -> Result<Chart>;
        fn collate(self: &mut Chart, artist: &[u8], title: &[u8], filename: &[u8]);
        fn cache_header(self: &Chart) -> Result<Header>;
        fn drop_notes(self: &mut Chart);
        #[derive(ExternType)]
        type Progress;
        fn progress() -> Box<Progress>;
        type BrowserGuard<'a>;
        fn browser_guard(self: &Progress) -> Box<BrowserGuard<'_>>;
        fn done(self: &Progress) -> bool;

        #[derive(ExternType)]
        type Store;
        fn songs(self: &Progress) -> &Store;
        fn store() -> Box<Store>;
        fn clear(self: &Store);
        #[cfg(feature = "native-tests")]
        #[cxx_name = "publish"]
        fn publish_copy(self: &Store, song: &Song);
        fn count(self: &Store) -> usize;
        fn changed(self: &Store) -> bool;
        #[cfg(feature = "native-tests")]
        #[rust_name = "copy_snapshot"]
        fn snapshot(self: &Store) -> Vec<Live>;
        #[cfg(feature = "native-tests")]
        #[rust_name = "copy_changes"]
        fn read_changes(self: &Store) -> Vec<Live>;
    }
}
