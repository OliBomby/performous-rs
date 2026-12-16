//! HTTP routes, playlist commands and the JSON format consumed by the web UI.
use crate::charts::ffi::SongInfo;
use serde_json::Value;
use std::fmt::Write;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "remote")]
pub mod ffi {
    extern "C++" {
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        #[cxx_name = "Song"]
        type LiveSong = crate::library::Song;
        include!("performous-core/src/charts.rs.h");
        #[namespace = "charts"]
        type SongInfo = crate::charts::ffi::SongInfo;
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Get {
        Index,
        Library,
        Language,
        Playlist,
        Timeout,
        File,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Operation {
        Reply,
        Add,
        Remove,
        Move,
        Search,
    }
    #[derive(Default, Debug)]
    struct Song {
        title: String,
        artist: String,
        edition: String,
        language: String,
        creator: String,
        provided_by: String,
        comment: String,
        error: bool,
        duration: f64,
    }
    #[derive(Debug)]
    struct Post {
        operation: Operation,
        song: Song,
        index: u32,
        position: u32,
        query: String,
        status: u16,
        message: String,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum List {
        Library,
        Search,
        Playlist,
    }
    struct Translation {
        key: String,
        text: String,
    }

    impl Vec<Song> {}
    impl Vec<Translation> {}

    extern "Rust" {
        fn song_snapshot(song: &LiveSong, duration: bool) -> Result<Song>;
        fn matches_song(self: &Song, song: &LiveSong) -> bool;
    }
}

use ffi::{Get, List, Operation, Post, Song, Translation};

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
    Song {
        title: info.title.clone(),
        artist: info.artist.clone(),
        edition: info.edition.clone(),
        language: info.language.clone(),
        creator: info.creator.clone(),
        provided_by: info.provider.clone(),
        comment: info.comment.clone(),
        error,
        duration,
    }
}

fn song_snapshot(song: &crate::library::Song, duration: bool) -> Result<Song, &'static str> {
    let chart = song.read().ok_or("Missing song")?;
    let seconds = if duration {
        chart.duration_seconds()
    } else {
        0.0
    };
    Ok(snapshot(
        &chart.info,
        chart.status == crate::library::ffi::LoadStatus::ParserError,
        seconds,
    ))
}

impl Song {
    fn matches_song(&self, song: &crate::library::Song) -> bool {
        song.read().is_some_and(|chart| self.matches(&chart.info))
    }
    pub fn matches(&self, info: &SongInfo) -> bool {
        self.title == info.title
            && self.artist == info.artist
            && self.edition == info.edition
            && self.language == info.language
            && self.creator == info.creator
            && self.provided_by == info.provider
            && self.comment == info.comment
    }

    fn parse(value: &Value) -> Option<Self> {
        let field = |key: &str| value.get(key)?.as_str().map(String::from);
        Some(Self {
            title: field("Title")?,
            artist: field("Artist")?,
            edition: field("Edition")?,
            language: field("Language")?,
            creator: field("Creator")?,
            provided_by: field("ProvidedBy")?,
            comment: field("Comment")?,
            ..Self::default()
        })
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
    let n = value.get(key)?.as_number()?;
    // cpprest truncates fractions and uses the low 32 bits for integers.
    if let Some(i) = n.as_u64() {
        Some(i as u32)
    } else if let Some(i) = n.as_i64() {
        Some(i as u32)
    } else {
        Some(n.as_f64()? as i64 as u32)
    }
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
            let Some(song) = Song::parse(&data) else {
                return Post::malformed();
            };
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
            if !data.is_object() {
                return Post::reply(400, "JSON Exception: not an object");
            }
            let Some(id) = index(&data, "songId") else {
                return Post::reply(400, "JSON Exception: not a number");
            };
            command.index = id;
            if path == "/api/remove" {
                if id as usize >= count {
                    return Post::reply(400, "Unknown song id.");
                }
                Operation::Remove
            } else {
                let Some(pos) = index(&data, "position") else {
                    return Post::reply(400, "JSON Exception: not a number");
                };
                if id as usize >= count {
                    return Post::reply(
                        400,
                        format!(
                            "Not gonna move the unknown song you've provided \"{}\". Please make a valid request.",
                            id.wrapping_add(1)
                        ),
                    );
                }
                if pos as usize >= count {
                    return Post::reply(
                        400,
                        format!(
                            "Not gonna move the song to \"{}\" since the list ain't that long. Please make a valid request.",
                            pos.wrapping_add(1)
                        ),
                    );
                }
                command.position = pos;
                Operation::Move
            }
        }
        _ => return Post::reply(404, format!("The path \"{path}\" was not found.")),
    };
    command
}

// Preserve the sorted object keys, UTF-8 and uppercase control escapes of
// the desktop API. Copy ordinary text in runs, including multibyte names.
fn string(out: &mut String, text: &str) {
    out.push('"');
    let mut start = 0;
    for (i, &b) in text.as_bytes().iter().enumerate() {
        if b >= 32 && b != b'"' && b != b'\\' {
            continue;
        }
        out.push_str(&text[start..i]);
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            8 => out.push_str("\\b"),
            12 => out.push_str("\\f"),
            _ => {
                let _ = write!(out, "\\u{b:04X}");
            }
        }
        start = i + 1;
    }
    out.push_str(&text[start..]);
    out.push('"');
}

// cpprest writes doubles with 17 significant digits (%g).
fn duration(out: &mut String, value: f64) {
    if !value.is_finite() {
        out.push_str("null");
        return;
    }
    if value.fract() == 0.0 && value.abs() < 1e17 {
        let _ = write!(out, "{value:.0}");
        return;
    }
    let digits = format!("{value:.16e}");
    let Some((mantissa, exponent)) = digits.split_once('e') else {
        return;
    };
    let exp = exponent.parse::<i32>().unwrap_or_default();
    if (-4..17).contains(&exp) {
        let decimal = format!("{value:.precision$}", precision = (16 - exp) as usize);
        out.push_str(decimal.trim_end_matches('0').trim_end_matches('.'));
    } else {
        out.push_str(mantissa.trim_end_matches('0').trim_end_matches('.'));
        let _ = write!(out, "e{exp:+03}");
    }
}

pub fn songs(list: List, rows: Vec<Song>) -> String {
    let mut out = String::with_capacity(rows.len() * 160 + 2);
    out.push('[');
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"Artist\":");
        string(&mut out, &row.artist);
        out.push_str(",\"Comment\":");
        string(&mut out, &row.comment);
        out.push_str(",\"Creator\":");
        string(&mut out, &row.creator);
        if list == List::Playlist {
            out.push_str(",\"Duration\":");
            duration(&mut out, row.duration);
        }
        out.push_str(",\"Edition\":");
        string(&mut out, &row.edition);
        out.push_str(",\"HasError\":");
        out.push_str(if row.error { "true" } else { "false" });
        out.push_str(",\"Language\":");
        string(&mut out, &row.language);
        out.push_str(",\"ProvidedBy\":");
        string(&mut out, &row.provided_by);
        out.push_str(",\"Title\":");
        string(&mut out, &row.title);
        if list == List::Library {
            out.push_str(",\"name\":");
            string(&mut out, &format!("{} {}", row.artist, row.title));
        }
        out.push('}');
    }
    out.push(']');
    out
}

pub fn translations(items: Vec<Translation>) -> String {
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
    let mut out = String::from("{");
    for (i, (key, text)) in sorted.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        string(&mut out, key);
        out.push(':');
        string(&mut out, text);
    }
    out.push('}');
    out
}
