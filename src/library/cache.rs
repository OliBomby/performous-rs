//! Each line is a complete song header. Change the cache filename if
//! required fields or the ordering of music slots changes.
use super::types::Header;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[derive(Default)]
pub struct Cache {
    pub songs: Vec<Header>,
    pub skipped: usize,
}

pub(super) fn track_names() -> impl Iterator<Item = &'static str> {
    [
        "background",
        "Instrumental",
        "Vocals",
        "Vocals backing",
        "Preview",
        "Guitar",
        "Bass",
        "Drums",
        "Drums snare",
        "Drums cymbals",
        "Drums toms",
        "Keyboard",
        "Coop guitar",
        "Rhythm guitar",
    ]
    .into_iter()
}

// Every completed row is self-contained and a corrupt line can be skipped.
fn parse_rows<T: From<Header>>(bytes: &[u8], mut running: impl FnMut() -> bool) -> io::Result<(Vec<T>, usize)> {
    let mut songs = Vec::new();
    let mut skipped = 0;
    let mut start = 0;
    for end in memchr::memchr_iter(b'\n', bytes).chain([bytes.len()]) {
        let row = &bytes[start..end];
        start = end + 1;
        if row.is_empty() {
            continue;
        }
        if !running() {
            return Err(io::Error::other("Song scan cancelled"));
        }
        match serde_json::from_slice::<Header>(row) {
            Ok(mut header) if !header.filename.is_empty() && header.vocals <= 65_536 => {
                header.status = header.status.min(1);
                songs.push(header.into());
            }
            _ => skipped += 1,
        }
    }
    Ok((songs, skipped))
}

pub(super) fn read_rows<T: From<Header>>(path: &Path, running: impl Fn() -> bool) -> io::Result<(Vec<T>, usize)> {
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

fn write_headers(mut out: impl Write, headers: Vec<Header>, running: &mut impl FnMut() -> bool) -> io::Result<bool> {
    for h in headers {
        if !running() {
            return Ok(false);
        }
        serde_json::to_writer(&mut out, &h)?;
        out.write_all(b"\n")?;
    }
    Ok(true)
}

pub fn save_cache(path: impl AsRef<Path>, headers: Vec<Header>) -> io::Result<()> {
    save_while(path.as_ref(), headers, || true)
}

pub(super) fn save_while(path: &Path, headers: Vec<Header>, running: impl FnMut() -> bool) -> io::Result<()> {
    crate::output::replace_while(path, false, running, |out, running| {
        write_headers(out, headers, running)
    })
}

#[test]
fn cancelled_cache_writes_keep_the_old_file_and_remove_incomplete_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("songs.json");
    fs::write(&path, b"[]").unwrap();
    for stop_after in [1, 3] {
        let mut checks = 0;
        save_while(&path, vec![Header::default(); 3], || {
            checks += 1;
            checks <= stop_after
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"[]");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn cancelled_cache_reads_stop_between_rows_without_accepting_a_partial_index() {
    let mut checks = 0;
    let result = parse_rows::<Header>(b"{}\nnull\n{}", || {
        checks += 1;
        checks <= 1
    });
    assert!(result.is_err());
    assert_eq!(checks, 2);
    assert_eq!(parse_rows::<Header>(b"[{}] true", || true).unwrap().1, 1);
}

#[test]
fn every_music_slot_round_trips_through_its_named_stem() {
    let header = Header {
        filename: "chart.txt".into(),
        music: std::array::from_fn(|i| format!("stem{i}.ogg")),
        ..Default::default()
    };
    let bytes = serde_json::to_vec(&header).unwrap();
    let (rows, skipped) = parse_rows::<Header>(&bytes, || true).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(rows[0].music, header.music);
    let music = super::types::Music::restore(&rows[0].music);
    for (i, name) in track_names().enumerate() {
        assert_eq!(music.track(name), header.music[i].as_bytes());
    }
    assert_eq!(music.cache_slots().unwrap(), header.music);
}
