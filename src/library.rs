//! Discovery and header caching for the song library.

mod cache;
mod file_clock;
pub(crate) use file_clock::sort_time;
mod chart;
mod song;
pub use song::{ChartRead, Live, Song};

mod import;
mod loader;
mod worker;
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
pub use scan::{Event, Scan, folders, scan};
pub(crate) use scan::{native_path, path};
pub use store::{Cached, Progress, Refresh, Reload, Store, progress, refresh, store};

pub mod types {
    pub use super::ChartCache;
    pub use crate::{
        assets::types::Name,
        charts::types::{DanceTracks, Format, SongInfo, Timeline, VocalParts},
        guitar::types::Part,
    };
    #[repr(u8)]
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum LoadPass {
        Header,
        Parse,
        Notes,
        Reload,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum LoadStatus {
        ParserError,
        Unloaded,
        Header,
        Full,
        /// Preserve unfamiliar status codes when rewriting an existing song cache.
        Unknown(i32),
    }

    impl From<i32> for LoadStatus {
        fn from(code: i32) -> Self {
            match code {
                -1 => Self::ParserError,
                0 => Self::Unloaded,
                1 => Self::Header,
                2 => Self::Full,
                other => Self::Unknown(other),
            }
        }
    }

    impl From<LoadStatus> for i32 {
        fn from(status: LoadStatus) -> Self {
            match status {
                LoadStatus::ParserError => -1,
                LoadStatus::Unloaded => 0,
                LoadStatus::Header => 1,
                LoadStatus::Full => 2,
                LoadStatus::Unknown(code) => code,
            }
        }
    }

    #[derive(Clone, Default)]
    pub struct Band {
        pub parts: Vec<Part>,
    }

    pub struct Chart {
        pub folder: std::path::PathBuf,
        pub filename: std::path::PathBuf,
        pub cache: Box<ChartCache>,
        pub status: LoadStatus,
        pub format: Format,
        pub random_index: i32,
        pub mtime: i64,
        pub has_bre: bool,
        pub warnings: String,
        pub info: SongInfo,
        pub music: Music,
        pub cover: Name,
        pub background: Name,
        pub video: Name,
        pub midi: Name,
        pub timeline: Timeline,
        pub vocals: VocalParts,
        pub band: Band,
        pub dance: DanceTracks,
    }
    #[derive(Default, Debug, Clone, serde::Serialize, serde::Deserialize)]
    pub struct Header {
        pub info: SongInfo,
        pub folder: String,
        pub filename: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub cover: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub background: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub midi: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub video: String,
        #[serde(deserialize_with = "crate::library::nullable_time")]
        pub preview_start: f64,
        pub duration: f64,
        pub music: [String; 14],
        pub media_fingerprint: u64,
        pub has_bpm: bool,
        pub bpm: f64,
        pub vocals: usize,
        pub keyboard: bool,
        pub drums: bool,
        pub dance: bool,
        pub guitars: bool,
        pub status: i32,
        pub mtime: i64,
    }
    #[derive(Debug, Clone)]
    pub struct Stem {
        // Standard track names are identical across the whole library.
        pub name: std::borrow::Cow<'static, str>,
        pub file: Vec<u8>,
    }
    #[derive(Default, Debug, Clone)]
    pub struct Music {
        pub stems: Vec<Stem>,
    }

    pub struct Source {
        pub format: Format,
        pub bytes: Vec<u8>,
    }
    #[derive(Default)]
    pub struct ParseReport {
        pub platform_error: bool,
        pub line: u32,
        pub warn: bool,
    }

    pub use super::{
        cache::Cache,
        directory::Action as FolderAction,
        export::{CoverError, ExportSong},
        media::{Asset, Discovery, MediaPath},
    };

    pub use crate::catalog::types::{ChartText, Text};
}

// JSON null encodes an unset chart time, distinct from an explicit zero.
pub(crate) fn nullable_time<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(<Option<f64> as serde::Deserialize>::deserialize(d)?.unwrap_or(f64::NAN))
}
