use super::types::Header;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[derive(Default)]
pub struct Cache {
    pub songs: Vec<Header>,
    pub skipped: usize,
}

const CACHE_VERSION: u32 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
enum Key {
    Artist,
    Background,
    Bass,
    Bpm,
    CacheVersion,
    CollateByArtist,
    CollateByArtistOnly,
    CollateByTitle,
    CollateByTitleOnly,
    Comment,
    Cover,
    Creator,
    DanceTracks,
    DrumTracks,
    Drums,
    DrumsCymbals,
    DrumsSnare,
    DrumsToms,
    Duration,
    Edition,
    End,
    Genre,
    Guitar,
    GuitarCoop,
    GuitarRhythm,
    GuitarTracks,
    Instrumental,
    Keyboard,
    KeyboardTracks,
    Language,
    LoadStatus,
    MediaFingerprint,
    MidiFile,
    Mtime,
    Preview,
    PreviewStart,
    ProvidedBy,
    SongFile,
    Start,
    Tags,
    Title,
    TxtFile,
    TxtFileFolder,
    Version,
    VideoFile,
    VideoGap,
    VocalTracks,
    Vocals,
    VocalsBacking,
    Year,
    #[serde(other)]
    Other,
}

// JSON property order for Header::music. See media::CACHE_TRACKS.
const MUSIC: [Key; 14] = [
    Key::SongFile,
    Key::Instrumental,
    Key::Vocals,
    Key::VocalsBacking,
    Key::Preview,
    Key::Guitar,
    Key::Bass,
    Key::Drums,
    Key::DrumsSnare,
    Key::DrumsCymbals,
    Key::DrumsToms,
    Key::Keyboard,
    Key::GuitarCoop,
    Key::GuitarRhythm,
];

struct Fields([Option<Value>; Key::Other as usize]);

impl Fields {
    fn take<T: serde::de::DeserializeOwned + Default>(&mut self, name: Key) -> Option<T> {
        match self.0[name as usize].take() {
            Some(value) => serde_json::from_value(value).ok(),
            None => Some(T::default()),
        }
    }

    fn decode(mut self) -> Option<Header> {
        let filename: String = self.take(Key::TxtFile)?;
        let vocals = self.take(Key::VocalTracks)?;
        // A forged count used to expand into an unbounded loop allocating
        // dummy tracks. Discard such cache entries and read the original song.
        if filename.is_empty() || vocals > 65_536 {
            return None;
        }
        let mut music = [const { String::new() }; 14];
        for (field, name) in music.iter_mut().zip(MUSIC) {
            *field = self.take(name)?;
        }
        // An omitted cue requests automatic timing. Old builds could save
        // that as an explicit zero, so recheck ambiguous rows on the next scan.
        let preview_start = match self.0[Key::PreviewStart as usize].take() {
            Some(value) => serde_json::from_value(value).ok()?,
            None => f64::NAN,
        };
        let mut mtime = self.take(Key::Mtime)?;
        if self.take::<u32>(Key::CacheVersion)? < CACHE_VERSION {
            // Earlier discovery could also assign an explicit file to a
            // second stem. Only the chart tells us which slot was intended.
            let duplicate = music
                .iter()
                .enumerate()
                .any(|(i, file)| !file.is_empty() && music[..i].contains(file));
            if preview_start == 0. || duplicate {
                mtime = 0;
            }
        }
        Some(Header {
            info: crate::charts::types::SongInfo {
                title: self.take(Key::Title)?,
                artist: self.take(Key::Artist)?,
                edition: self.take(Key::Edition)?,
                tags: self.take(Key::Tags)?,
                version: self.take(Key::Version)?,
                year: self.take(Key::Year)?,
                language: self.take(Key::Language)?,
                creator: self.take(Key::Creator)?,
                provider: self.take(Key::ProvidedBy)?,
                comment: self.take(Key::Comment)?,
                genre: self.take(Key::Genre)?,
                start: self.take(Key::Start)?,
                end: self.take(Key::End)?,
                video_gap: self.take(Key::VideoGap)?,
            },
            folder: self.take(Key::TxtFileFolder)?,
            filename,
            cover: self.take(Key::Cover)?,
            background: self.take(Key::Background)?,
            media_fingerprint: self.take(Key::MediaFingerprint)?,
            midi: self.take(Key::MidiFile)?,
            video: self.take(Key::VideoFile)?,
            preview_start,
            duration: self.take(Key::Duration)?,
            music,
            has_bpm: self.0[Key::Bpm as usize].is_some(),
            bpm: self.take(Key::Bpm)?,
            vocals,
            keyboard: self.take(Key::KeyboardTracks)?,
            drums: self.take(Key::DrumTracks)?,
            dance: self.take(Key::DanceTracks)?,
            guitars: self.take(Key::GuitarTracks)?,
            status: self.take::<i32>(Key::LoadStatus)?.min(1),
            mtime,
            // The current locale and ignore list determine the collation keys
            // at load time, even if the cached file already contains them.
            ..Header::default()
        })
    }
}

// Read each value once. A duplicate property replaces even a wrongly typed
// earlier value. Only after the object ends can we decide to skip a bad row.
struct ReadRow;

impl<'de> DeserializeSeed<'de> for ReadRow {
    type Value = Option<Header>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ReadRow {
    type Value = Option<Header>;

    fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("a song cache entry")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut row = Fields([const { None }; Key::Other as usize]);
        while let Some(key) = map.next_key::<Key>()? {
            let value = map.next_value::<Value>()?;
            if !matches!(key, Key::Other) {
                row.0[key as usize] = Some(value);
            }
        }
        Ok(row.decode())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<Value>()?.is_some() {}
        Ok(None)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }
}

// nlohmann::json wrote objects in key order. Emit that order directly,
// borrowing the strings from the header until the row is complete.
pub(super) struct CacheRow<'a>(pub(super) &'a Header);

fn text<M: SerializeMap>(row: &mut M, key: Key, value: &str) -> Result<(), M::Error> {
    if !value.is_empty() {
        row.serialize_entry(&key, value)?;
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
        text(&mut row, Key::Artist, &info.artist)?;
        text(&mut row, Key::Background, &h.background)?;
        text(&mut row, Key::Bass, bass)?;
        if h.has_bpm {
            row.serialize_entry(&Key::Bpm, &h.bpm)?;
        }
        row.serialize_entry(&Key::CacheVersion, &CACHE_VERSION)?;
        row.serialize_entry(&Key::CollateByArtist, &h.by_artist)?;
        row.serialize_entry(&Key::CollateByArtistOnly, &h.artist_only)?;
        row.serialize_entry(&Key::CollateByTitle, &h.by_title)?;
        row.serialize_entry(&Key::CollateByTitleOnly, &h.title_only)?;
        text(&mut row, Key::Comment, &info.comment)?;
        text(&mut row, Key::Cover, &h.cover)?;
        text(&mut row, Key::Creator, &info.creator)?;
        row.serialize_entry(&Key::DanceTracks, &h.dance)?;
        row.serialize_entry(&Key::DrumTracks, &h.drums)?;
        text(&mut row, Key::Drums, drums)?;
        text(&mut row, Key::DrumsCymbals, cymbals)?;
        text(&mut row, Key::DrumsSnare, snare)?;
        text(&mut row, Key::DrumsToms, toms)?;
        text(&mut row, Key::Edition, &info.edition)?;
        if !info.end.is_nan() {
            row.serialize_entry(&Key::End, &info.end)?;
        }
        text(&mut row, Key::Genre, &info.genre)?;
        text(&mut row, Key::Guitar, guitar)?;
        text(&mut row, Key::GuitarCoop, coop)?;
        text(&mut row, Key::GuitarRhythm, rhythm)?;
        row.serialize_entry(&Key::GuitarTracks, &h.guitars)?;
        text(&mut row, Key::Instrumental, instrumental)?;
        text(&mut row, Key::Keyboard, keyboard)?;
        row.serialize_entry(&Key::KeyboardTracks, &h.keyboard)?;
        text(&mut row, Key::Language, &info.language)?;
        row.serialize_entry(&Key::LoadStatus, &h.status.min(1))?;
        row.serialize_entry(&Key::MediaFingerprint, &h.media_fingerprint)?;
        text(&mut row, Key::MidiFile, &h.midi)?;
        row.serialize_entry(&Key::Mtime, &h.mtime)?;
        text(&mut row, Key::Preview, preview)?;
        if !h.preview_start.is_nan() {
            row.serialize_entry(&Key::PreviewStart, &h.preview_start)?;
        }
        text(&mut row, Key::ProvidedBy, &info.provider)?;
        text(&mut row, Key::SongFile, song)?;
        if !info.start.is_nan() {
            row.serialize_entry(&Key::Start, &info.start)?;
        }
        text(&mut row, Key::Tags, &info.tags)?;
        text(&mut row, Key::Title, &info.title)?;
        text(&mut row, Key::TxtFile, &h.filename)?;
        text(&mut row, Key::TxtFileFolder, &h.folder)?;
        text(&mut row, Key::Version, &info.version)?;
        text(&mut row, Key::VideoFile, &h.video)?;
        if !info.video_gap.is_nan() {
            row.serialize_entry(&Key::VideoGap, &info.video_gap)?;
        }
        if h.vocals != 0 {
            row.serialize_entry(&Key::VocalTracks, &h.vocals)?;
        }
        text(&mut row, Key::Vocals, vocals)?;
        text(&mut row, Key::VocalsBacking, backing)?;
        if info.year != 0 {
            row.serialize_entry(&Key::Year, &info.year)?;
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
            let Some(row) = seq.next_element_seed(ReadRow)? else {
                return Ok(skipped);
            };
            if let Some(header) = row {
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
    running: impl FnMut() -> bool,
) -> io::Result<()> {
    crate::output::replace_while(path, false, running, |out, running| {
        write_headers(out, headers, running)
    })
}

#[test]
fn legacy_duplicate_audio_assignments_trigger_rediscovery() {
    let bytes =
        br#"[{"txtFile":"a.txt","mtime":42,"vocals":"vocals.ogg","songFile":"vocals.ogg"}]"#;
    let (rows, _) = parse_rows::<Header>(bytes, || true).unwrap();
    assert_eq!(rows[0].mtime, 0);
}

#[test]
fn legacy_zero_cues_are_rechecked_once_against_the_chart() {
    // Older builds also wrote zero after reading a missing cue.
    let bytes = br#"[{"txtFile":"a.txt","mtime":42,"previewStart":0}]"#;
    let (rows, _) = parse_rows::<Header>(bytes, || true).unwrap();
    assert_eq!(rows[0].mtime, 0);
    let explicit = Header {
        mtime: 42,
        ..rows.into_iter().next().unwrap()
    };
    let bytes = serde_json::to_vec(&[CacheRow(&explicit)]).unwrap();
    let (rows, _) = parse_rows::<Header>(&bytes, || true).unwrap();
    assert_eq!(rows[0].mtime, 42);
    assert_eq!(rows[0].preview_start, 0.);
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
