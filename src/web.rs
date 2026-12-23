//! HTTP routes, playlist commands and the JSON format consumed by the web UI.
use crate::charts::types::SongInfo;
use serde::{Serialize, Serializer, ser::SerializeSeq};
use serde_json::Value;

#[cfg(feature = "webserver")]
pub(crate) const LABELS: &[&str] = &[
    "Performous web frontend",
    "View database",
    "View playlist",
    "Search and add",
    "Request as",
    "Your name (optional)",
    "Requested by",
    "Name must be 24 characters or fewer.",
    "Sort by",
    "Artist",
    "Title",
    "Language",
    "Edition",
    "Creator",
    "Sort order",
    "Normal",
    "Inverted",
    "Update every 10 sec",
    "Refresh database",
    "Upcoming songs",
    "Refresh playlist",
    "Web interface by Niek Nooijens and Arjan Speiard, for full credits regarding Performous see /docs/Authors.txt",
    "Search",
    "Available songs",
    "Search for songs",
    "Yes",
    "No",
    "Move up",
    "Move down",
    "Set position",
    "Remove song",
    "Desired position of song",
    "Cancel",
    "Successfully removed song from playlist.",
    "Failed removing song from playlist!",
    "Successfully changed position of song.",
    "Failed changing position of song!",
    "Successfully moved song up.",
    "Failed moving song up!",
    "Successfully moved song down.",
    "Failed moving song down!",
    "Successfully added song to the playlist.",
    "Failed adding song to the playlist!",
    "No songs found with current filter.",
    "Has error",
];

pub mod types {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    pub enum Get {
        Index,
        Library,
        Language,
        Playlist,
        Timeout,
        File,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    pub enum Operation {
        Reply,
        Add,
        Remove,
        Move,
        Search,
    }
    #[derive(Default, Debug, serde::Serialize, serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    pub struct Song {
        pub title: String,
        pub artist: String,
        pub edition: String,
        pub language: String,
        pub creator: String,
        pub provided_by: String,
        pub comment: String,
        #[serde(rename = "HasError", skip_deserializing)]
        pub error: bool,
        #[serde(skip)]
        pub duration: f64,
        #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
        pub entry_id: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub requested_by: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub chart_id: Option<u32>,
    }
    #[derive(Debug)]
    pub struct Post {
        pub operation: Operation,
        pub song: Song,
        pub index: u32,
        pub entry_id: Option<u64>,
        pub position: u32,
        pub query: String,
        pub status: u16,
        pub message: String,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(u8)]
    pub enum List {
        Library,
        Search,
        Playlist,
    }
    pub struct Translation {
        pub key: String,
        pub text: String,
    }
}

use types::{Get, List, Operation, Post, Song, Translation};

pub fn get(path: &str) -> Get {
    match path {
        "/" => Get::Index,
        "/api/getDataBase.json" => Get::Library,
        "/api/language" => Get::Language,
        "/api/getCurrentPlaylist.json" => Get::Playlist,
        "/api/getplaylistTimeout" => Get::Timeout,
        _ => Get::File,
    }
}

pub fn mime(path: &str) -> &'static str {
    if path.contains(".html") {
        "text/html"
    } else if path.contains(".js") {
        "text/javascript"
    } else if path.contains(".css") {
        "text/css"
    } else {
        ""
    }
}

pub fn snapshot(info: &SongInfo, error: bool, duration: f64) -> Song {
    let mut row = Song::default();
    row.set_metadata(info, error);
    row.duration = duration;
    row
}

impl Song {
    fn set_metadata(&mut self, info: &SongInfo, error: bool) {
        self.title.clone_from(&info.title);
        self.artist.clone_from(&info.artist);
        self.edition.clone_from(&info.edition);
        self.language.clone_from(&info.language);
        self.creator.clone_from(&info.creator);
        self.provided_by.clone_from(&info.provider);
        self.comment.clone_from(&info.comment);
        self.error = error;
    }
}

#[cfg(feature = "webserver")]
pub(crate) fn playlist_song(song: &crate::library::Song) -> Song {
    let chart = song.read();
    let mut row = snapshot(
        &chart.info,
        chart.status == crate::library::types::LoadStatus::ParserError,
        chart.cached_duration(),
    );
    if row.duration < 1. {
        // Never block a stage edit on an uncached playlist file probe.
        let path = chart.music.backing_audio().to_vec();
        drop(chart);
        row.duration = crate::library::types::Chart::probe_duration(&path).unwrap_or_default();
        if row.duration >= 1. {
            let chart = song.read();
            if chart.music.backing_audio() == path {
                chart.set_cached_duration(row.duration);
            }
        }
    }
    row
}

impl Song {
    pub fn matches(&self, info: &SongInfo) -> bool {
        self.title == info.title
            && self.artist == info.artist
            && self.edition == info.edition
            && self.language == info.language
            && self.creator == info.creator
            && self.provided_by == info.provider
            && self.comment == info.comment
    }

    pub fn unavailable(&self, broken: bool) -> String {
        let reason = if broken {
            "Song load status is error. Please check what's wrong with it."
        } else {
            "was not found."
        };
        format!("Song \"{} - {}\" {reason}", self.artist, self.title)
    }
}

impl Post {
    fn reply(status: u16, message: impl Into<String>) -> Self {
        Self {
            operation: Operation::Reply,
            song: Song::default(),
            index: 0,
            entry_id: None,
            position: 0,
            query: String::new(),
            status,
            message: message.into(),
        }
    }

    fn malformed() -> Self {
        Self::reply(400, "Post body is malformed. Please make a valid request.")
    }
}

fn index(value: &Value, key: &str) -> Option<u32> {
    u32::try_from(value.get(key)?.as_u64()?).ok()
}

pub fn post(path: &str, body: &[u8], count: usize) -> Post {
    let Ok(data) = serde_json::from_slice::<Value>(body) else {
        return Post::malformed();
    };
    if data.is_null() {
        return Post::malformed();
    }
    let mut command = Post::reply(200, "success");
    command.operation = match path {
        "/api/add" => {
            let Ok(mut song) = serde_json::from_value::<Song>(data) else {
                return Post::malformed();
            };
            if let Some(name) = song.requested_by.as_deref() {
                let name = name.trim();
                // HTML maxlength counts UTF-16 code units.
                if name.encode_utf16().count() > 24
                    || name
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
                {
                    return Post::reply(400, "Invalid requester name.");
                }
                song.requested_by = (!name.is_empty()).then(|| name.to_owned());
            }
            command.song = song;
            Operation::Add
        }
        "/api/search" => {
            let Some(text) = data.get("query").and_then(Value::as_str) else {
                return Post::malformed();
            };
            command.query = text.to_owned();
            Operation::Search
        }
        "/api/remove" | "/api/setposition" => {
            if count == 0 {
                return Post::reply(400, "Playlist is empty.");
            }
            let Some(id) = index(&data, "songId") else {
                return Post::reply(400, "songId must be a non-negative integer.");
            };
            if id as usize >= count {
                return Post::reply(400, "Unknown song id.");
            }
            command.index = id;
            if let Some(value) = data.get("entryId") {
                let Some(entry_id) = value.as_u64() else {
                    return Post::reply(400, "Invalid playlist entry ID.");
                };
                command.entry_id = Some(entry_id);
            }
            if path == "/api/remove" {
                Operation::Remove
            } else {
                let Some(pos) = index(&data, "position") else {
                    return Post::reply(400, "position must be a non-negative integer.");
                };
                if pos as usize >= count {
                    return Post::reply(400, "Position is outside the playlist.");
                }
                command.position = pos;
                Operation::Move
            }
        }
        _ => return Post::reply(404, format!("The path \"{path}\" was not found.")),
    };
    command
}

#[derive(Serialize)]
struct SongRow<'a> {
    #[serde(flatten)]
    song: &'a Song,
    #[serde(rename = "Duration", skip_serializing_if = "Option::is_none")]
    duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<std::fmt::Arguments<'a>>,
}

impl Song {
    fn write_row<S: SerializeSeq>(&self, list: List, seq: &mut S) -> Result<(), S::Error> {
        if list == List::Search {
            return seq.serialize_element(self);
        }
        seq.serialize_element(&SongRow {
            song: self,
            duration: (list == List::Playlist).then_some(self.duration),
            name: (list == List::Library).then_some(format_args!("{} {}", self.artist, self.title)),
        })
    }
}

fn song_buffer(list: List, count: usize) -> Vec<u8> {
    // Library rows repeat the artist and title in the display name.
    let bytes = if list == List::Library { 240 } else { 176 };
    Vec::with_capacity(count * bytes + 2)
}

pub fn songs(list: List, rows: &[Song]) -> serde_json::Result<String> {
    if list == List::Search {
        return serde_json::to_string(rows);
    }
    let mut out = song_buffer(list, rows.len());
    let mut serializer = serde_json::Serializer::new(&mut out);
    let mut seq = serializer.serialize_seq(Some(rows.len()))?;
    for song in rows {
        song.write_row(list, &mut seq)?;
    }
    seq.end()?;
    Ok(String::from_utf8(out).expect("serde_json emits UTF-8"))
}

#[cfg(feature = "webserver")]
pub(crate) fn browse<'a>(
    list: List,
    rows: impl ExactSizeIterator<Item = &'a crate::library::Live>,
) -> crate::graph::AssetResult<String> {
    let mut out = song_buffer(list, rows.len());
    let mut serializer = serde_json::Serializer::new(&mut out);
    let mut seq = serializer.serialize_seq(Some(rows.len()))?;
    // Reuse the strings for the next snapshot. Release each chart lock
    // before encoding the row or reading another chart.
    let mut row = Song::default();
    for live in rows {
        row.chart_id = Some(live.id);
        let chart = live.song.read();
        row.set_metadata(
            &chart.info,
            chart.status == crate::library::types::LoadStatus::ParserError,
        );
        drop(chart);
        row.write_row(list, &mut seq)?;
    }
    seq.end()?;
    Ok(String::from_utf8(out).expect("serde_json emits UTF-8"))
}

pub fn translations(items: Vec<Translation>) -> serde_json::Result<String> {
    let mut sorted = std::collections::BTreeMap::new();
    for item in items {
        let key = if item.key
            == "web interface by niek nooijens and arjan speiard, for full credits regarding performous see /docs/authors.txt"
        {
            "credits".to_owned()
        } else {
            item.key.replace(' ', "_")
        };
        sorted.insert(key, item.text);
    }
    serde_json::to_string(&sorted)
}
