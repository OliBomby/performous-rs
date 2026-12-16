use super::ffi::Header;
use serde::de::{Deserializer, SeqAccess, Visitor};
use serde::ser::{SerializeSeq, Serializer};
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
struct Rows<'a, T, F> {
    songs: &'a mut Vec<T>,
    running: F,
}

impl<'de, T: From<Header>, F: FnMut() -> bool> Visitor<'de> for Rows<'_, T, F> {
    type Value = usize;

    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("a sequence")
    }

    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<usize, A::Error> {
        let mut skipped = 0;
        while (self.running)() {
            let Some(value) = seq.next_element::<Value>()? else {
                return Ok(skipped);
            };
            if let Some(header) = decode(value) {
                self.songs.push(header.into());
            } else {
                skipped += 1;
            }
        }
        Err(serde::de::Error::custom("Song scan cancelled"))
    }
}

fn parse_rows<T: From<Header>>(
    bytes: &[u8],
    running: impl FnMut() -> bool,
) -> io::Result<(Vec<T>, usize)> {
    let mut json =
        serde_json::Deserializer::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes));
    let mut songs = Vec::new();
    let skipped = json.deserialize_seq(Rows {
        songs: &mut songs,
        running,
    })?;
    json.end()?;
    Ok((songs, skipped))
}

pub(super) fn read_rows<T: From<Header>>(
    path: &Path,
    running: impl Fn() -> bool,
) -> io::Result<(Vec<T>, usize)> {
    if !running() {
        return Ok(Default::default());
    }
    let bytes = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(e),
    };
    parse_rows(&bytes, running)
}

pub fn read_cache(path: impl AsRef<Path>) -> io::Result<Cache> {
    let (songs, skipped) = read_rows(path.as_ref(), || true)?;
    Ok(Cache { songs, skipped })
}

fn write_headers(
    out: impl Write,
    headers: Vec<Header>,
    running: &mut impl FnMut() -> bool,
) -> io::Result<bool> {
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(out, formatter);
    let mut seq = serializer.serialize_seq(Some(headers.len()))?;
    for header in headers {
        if !running() {
            return Ok(false);
        }
        seq.serialize_element(&encode(header))?;
    }
    seq.end()?;
    Ok(true)
}

pub fn save_cache(path: impl AsRef<Path>, headers: Vec<Header>) -> io::Result<()> {
    save_while(path.as_ref(), headers, || true)
}

pub(super) fn save_while(
    path: &Path,
    headers: Vec<Header>,
    mut running: impl FnMut() -> bool,
) -> io::Result<()> {
    // A previous process may have exited mid-save and left its name behind.
    // Claim a fresh file in the same directory so replacement stays atomic.
    let pid = std::process::id();
    let mut temp = path.with_extension(format!("json.{pid}.tmp"));
    let mut retry = 0u64;
    let file = loop {
        match File::create_new(&temp) {
            Ok(file) => break file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if !running() {
                    return Ok(());
                }
                retry += 1;
                temp = path.with_extension(format!("json.{pid}.{retry}.tmp"));
            }
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        let mut out = BufWriter::new(file);
        if !write_headers(&mut out, headers, &mut running)? {
            // Discard the buffered tail without flushing a cancelled scan.
            drop(out.into_parts());
            return Ok(false);
        }
        out.flush()?;
        drop(out);
        if !running() {
            return Ok(false);
        }
        fs::rename(&temp, path)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(temp);
    }
    result.map(|_| ())
}

#[test]
fn cancelled_cache_writes_keep_the_old_file_and_remove_incomplete_output() {
    let dir = std::env::temp_dir().join(format!("performous-cancel-write-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("songs.json");
    fs::write(&path, b"[]").unwrap();
    for stop_after in [1, 3] {
        let mut checks = 0;
        save_while(&path, vec![Header::default(); 3], || {
            checks += 1;
            checks <= stop_after
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"[]");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cancelled_cache_reads_stop_between_rows_without_accepting_a_partial_index() {
    let mut checks = 0;
    let result = parse_rows::<Header>(br#"[{},null,{}]"#, || {
        checks += 1;
        checks <= 1
    });
    assert!(result.is_err());
    assert_eq!(checks, 2);
    assert!(parse_rows::<Header>(b"[{}] true", || true).is_err());
}
