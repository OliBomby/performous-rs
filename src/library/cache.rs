use super::ffi::Header;
use serde::de::{Deserializer, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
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

// nlohmann::json wrote objects in key order. Emit that order directly,
// borrowing the strings from the header until the row is complete.
pub(super) struct CacheRow<'a>(pub(super) &'a Header);

fn text<M: SerializeMap>(row: &mut M, key: &str, value: &str) -> Result<(), M::Error> {
    if !value.is_empty() {
        row.serialize_entry(key, value)?;
    }
    Ok(())
}

impl Serialize for CacheRow<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let h = self.0;
        let info = &h.info;
        let mut row = serializer.serialize_map(None)?;
        let [
            song,
            instrumental,
            vocals,
            backing,
            preview,
            guitar,
            bass,
            drums,
            snare,
            cymbals,
            toms,
            keyboard,
            coop,
            rhythm,
        ] = &h.music;
        text(&mut row, "artist", &info.artist)?;
        text(&mut row, "background", &h.background)?;
        text(&mut row, "bass", bass)?;
        if h.has_bpm {
            row.serialize_entry("bpm", &h.bpm)?;
        }
        row.serialize_entry("collateByArtist", &h.by_artist)?;
        row.serialize_entry("collateByArtistOnly", &h.artist_only)?;
        row.serialize_entry("collateByTitle", &h.by_title)?;
        row.serialize_entry("collateByTitleOnly", &h.title_only)?;
        text(&mut row, "comment", &info.comment)?;
        text(&mut row, "cover", &h.cover)?;
        text(&mut row, "creator", &info.creator)?;
        row.serialize_entry("danceTracks", &h.dance)?;
        row.serialize_entry("drumTracks", &h.drums)?;
        text(&mut row, "drums", drums)?;
        text(&mut row, "drumsCymbals", cymbals)?;
        text(&mut row, "drumsSnare", snare)?;
        text(&mut row, "drumsToms", toms)?;
        text(&mut row, "edition", &info.edition)?;
        if !info.end.is_nan() {
            row.serialize_entry("end", &info.end)?;
        }
        text(&mut row, "genre", &info.genre)?;
        text(&mut row, "guitar", guitar)?;
        text(&mut row, "guitarCoop", coop)?;
        text(&mut row, "guitarRhythm", rhythm)?;
        row.serialize_entry("guitarTracks", &h.guitars)?;
        text(&mut row, "instrumental", instrumental)?;
        text(&mut row, "keyboard", keyboard)?;
        row.serialize_entry("keyboardTracks", &h.keyboard)?;
        text(&mut row, "language", &info.language)?;
        row.serialize_entry("loadStatus", &h.status.min(1))?;
        text(&mut row, "midiFile", &h.midi)?;
        row.serialize_entry("mtime", &h.mtime)?;
        text(&mut row, "preview", preview)?;
        if !h.preview_start.is_nan() {
            row.serialize_entry("previewStart", &h.preview_start)?;
        }
        text(&mut row, "providedBy", &info.provider)?;
        text(&mut row, "songFile", song)?;
        if !info.start.is_nan() {
            row.serialize_entry("start", &info.start)?;
        }
        text(&mut row, "tags", &info.tags)?;
        text(&mut row, "title", &info.title)?;
        text(&mut row, "txtFile", &h.filename)?;
        text(&mut row, "txtFileFolder", &h.folder)?;
        text(&mut row, "version", &info.version)?;
        text(&mut row, "videoFile", &h.video)?;
        if !info.video_gap.is_nan() {
            row.serialize_entry("videoGap", &info.video_gap)?;
        }
        if h.vocals != 0 {
            row.serialize_entry("vocalTracks", &h.vocals)?;
        }
        text(&mut row, "vocals", vocals)?;
        text(&mut row, "vocalsBacking", backing)?;
        if info.year != 0 {
            row.serialize_entry("year", &info.year)?;
        }
        row.end()
    }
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
        seq.serialize_element(&CacheRow(&header))?;
    }
    SerializeSeq::end(seq)?;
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
