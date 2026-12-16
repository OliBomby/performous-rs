use super::ffi::Header;
use serde::ser::{SerializeSeq, Serializer};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

#[derive(Default)]
pub struct Cache {
    pub songs: Vec<Header>,
    pub skipped: usize,
}

// JSON property order for Header::music. See media::CACHE_TRACKS.
const MUSIC: [&str; 14] = [
    "songFile",
    "instrumental",
    "vocals",
    "vocalsBacking",
    "preview",
    "guitar",
    "bass",
    "drums",
    "drumsSnare",
    "drumsCymbals",
    "drumsToms",
    "keyboard",
    "guitarCoop",
    "guitarRhythm",
];

fn take<T: serde::de::DeserializeOwned + Default>(
    row: &mut Map<String, Value>,
    name: &str,
) -> Option<T> {
    match row.remove(name) {
        Some(value) => serde_json::from_value(value).ok(),
        None => Some(T::default()),
    }
}

fn decode(value: Value) -> Option<Header> {
    let Value::Object(mut row) = value else {
        return None;
    };
    let filename: String = take(&mut row, "txtFile")?;
    let vocals = take(&mut row, "vocalTracks")?;
    // A forged count used to expand into an unbounded loop allocating
    // dummy tracks. Discard such cache entries and read the original song.
    if filename.is_empty() || vocals > 65_536 {
        return None;
    }
    let mut music = [const { String::new() }; 14];
    for (field, name) in music.iter_mut().zip(MUSIC) {
        *field = take(&mut row, name)?;
    }
    Some(Header {
        info: crate::charts::ffi::SongInfo {
            title: take(&mut row, "title")?,
            artist: take(&mut row, "artist")?,
            edition: take(&mut row, "edition")?,
            tags: take(&mut row, "tags")?,
            version: take(&mut row, "version")?,
            year: take(&mut row, "year")?,
            language: take(&mut row, "language")?,
            creator: take(&mut row, "creator")?,
            provider: take(&mut row, "providedBy")?,
            comment: take(&mut row, "comment")?,
            genre: take(&mut row, "genre")?,
            start: take(&mut row, "start")?,
            end: take(&mut row, "end")?,
            video_gap: take(&mut row, "videoGap")?,
        },
        folder: take(&mut row, "txtFileFolder")?,
        filename,
        cover: take(&mut row, "cover")?,
        background: take(&mut row, "background")?,
        midi: take(&mut row, "midiFile")?,
        video: take(&mut row, "videoFile")?,
        preview_start: take(&mut row, "previewStart")?,
        duration: take(&mut row, "duration")?,
        music,
        has_bpm: row.contains_key("bpm"),
        bpm: take(&mut row, "bpm")?,
        vocals,
        keyboard: take(&mut row, "keyboardTracks")?,
        drums: take(&mut row, "drumTracks")?,
        dance: take(&mut row, "danceTracks")?,
        guitars: take(&mut row, "guitarTracks")?,
        status: take::<i32>(&mut row, "loadStatus")?.min(1),
        mtime: take(&mut row, "mtime")?,
        // The current locale and ignore list determine the collation keys
        // at load time, even if the cached file already contains them.
        ..Header::default()
    })
}

pub(super) fn encode(h: Header) -> Value {
    let mut obj = Map::new();
    for (key, value) in [
        ("txtFileFolder", h.folder),
        ("txtFile", h.filename),
        ("title", h.info.title),
        ("artist", h.info.artist),
        ("edition", h.info.edition),
        ("tags", h.info.tags),
        ("version", h.info.version),
        ("language", h.info.language),
        ("creator", h.info.creator),
        ("providedBy", h.info.provider),
        ("comment", h.info.comment),
        ("genre", h.info.genre),
        ("cover", h.cover),
        ("background", h.background),
        ("midiFile", h.midi),
        ("videoFile", h.video),
    ]
    .into_iter()
    .chain(MUSIC.into_iter().zip(h.music))
    {
        if !value.is_empty() {
            obj.insert(key.into(), value.into());
        }
    }
    if h.info.year != 0 {
        obj.insert("year".into(), h.info.year.into());
    }
    for (key, value) in [
        ("start", h.info.start),
        ("end", h.info.end),
        ("videoGap", h.info.video_gap),
        ("previewStart", h.preview_start),
    ] {
        if !value.is_nan() {
            obj.insert(key.into(), value.into());
        }
    }
    if h.has_bpm {
        obj.insert("bpm".into(), h.bpm.into());
    }
    if h.vocals != 0 {
        obj.insert("vocalTracks".into(), h.vocals.into());
    }
    obj.insert("keyboardTracks".into(), h.keyboard.into());
    obj.insert("drumTracks".into(), h.drums.into());
    obj.insert("danceTracks".into(), h.dance.into());
    obj.insert("guitarTracks".into(), h.guitars.into());
    obj.insert("loadStatus".into(), h.status.min(1).into());
    obj.insert("collateByTitle".into(), h.by_title.into());
    obj.insert("collateByTitleOnly".into(), h.title_only.into());
    obj.insert("collateByArtist".into(), h.by_artist.into());
    obj.insert("collateByArtistOnly".into(), h.artist_only.into());
    obj.insert("mtime".into(), h.mtime.into());
    Value::Object(obj)
}

// Consume one JSON object at a time. Invalid rows are counted, but a
// syntax error anywhere in the file still invalidates the entire cache.
struct Row<T>(Option<T>);

impl<'de, T: From<Header>> Deserialize<'de> for Row<T> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        Ok(Self(decode(Value::deserialize(input)?).map(T::from)))
    }
}

pub(super) fn read_rows<T: From<Header>>(path: &Path) -> io::Result<(Vec<T>, usize)> {
    let bytes = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e),
    };
    let rows: Vec<Row<T>> =
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
    let count = rows.len();
    let songs: Vec<_> = rows.into_iter().filter_map(|row| row.0).collect();
    let skipped = count - songs.len();
    Ok((songs, skipped))
}

pub fn read_cache(path: impl AsRef<Path>) -> io::Result<Cache> {
    let (songs, skipped) = read_rows(path.as_ref())?;
    Ok(Cache { songs, skipped })
}

fn write_headers(out: impl Write, headers: Vec<Header>) -> io::Result<()> {
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(out, formatter);
    let mut seq = serializer.serialize_seq(Some(headers.len()))?;
    for header in headers {
        seq.serialize_element(&encode(header))?;
    }
    seq.end()?;
    Ok(())
}

pub fn save_cache(path: impl AsRef<Path>, headers: Vec<Header>) -> io::Result<()> {
    let path = path.as_ref();
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let file = File::create_new(&temp)?;
    let result = (|| {
        let mut out = BufWriter::new(file);
        write_headers(&mut out, headers)?;
        out.flush()?;
        drop(out);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
