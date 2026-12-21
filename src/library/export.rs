//! --songlist writes a snapshot in artist order without moving its strings or cover paths.
use super::path;
use crate::output::replace_file;
use crate::xml::escape;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

#[derive(Debug, Default)]
pub struct ExportSong {
    pub artist_key: String,
    pub title_key: String,
    pub artist: String,
    pub title: String,
    pub cover: Vec<u8>,
}
#[derive(Debug)]
pub struct CoverError {
    pub index: usize,
    pub message: String,
}

fn cover_link(target: &Path, index: usize) -> io::Result<Option<String>> {
    if !target.exists() {
        return Ok(None);
    }
    // Keep the relative link location and .jpg suffix used by existing exports.
    let link = format!("covers/{index:04}.jpg");
    if Path::new(&link).is_symlink() {
        fs::remove_file(&link)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, &link)?;
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(target, &link)?;
    Ok(Some(link))
}

fn element(out: &mut impl Write, indent: &str, name: &str, text: &str) -> io::Result<()> {
    write!(out, "{indent}<{name}>")?;
    escape(out, text, false)?;
    writeln!(out, "</{name}>")
}

pub fn export_songs(folder: &[u8], songs: &[ExportSong]) -> io::Result<Vec<CoverError>> {
    write_rows(folder, songs.iter().enumerate())
}

// Build each ICU key once, after releasing the browser lock. Cover links
// follow the platform's order for rows with identical collation keys.
pub(super) fn artist_order(
    rows: &[ExportSong],
    mut encode: impl FnMut(&str, &mut [u8]) -> io::Result<i32>,
) -> io::Result<Vec<usize>> {
    let mut keys = Vec::with_capacity(rows.len());
    let invalid =
        || io::Error::other("unicode/error: Sorting comparison error in CmpByField<std::string> ");
    for row in rows {
        let text = &row.artist_key;
        let mut bytes = vec![0; text.len().saturating_add(16)];
        let needed = encode(text, &mut bytes)?;
        if needed <= 0 {
            return Err(invalid());
        }
        let length = needed as usize;
        if length > bytes.len() {
            bytes.resize(length, 0);
            if encode(text, &mut bytes)? != needed {
                return Err(invalid());
            }
        }
        bytes.truncate(length);
        keys.push(bytes);
    }
    #[cfg(performous_native_sort)]
    {
        use crate::platform::reference::ffi::{SortKey, native_order};
        let keys: Vec<_> = keys.into_iter().map(|bytes| SortKey { bytes }).collect();
        native_order(&keys).map_err(io::Error::other)
    }
    #[cfg(not(performous_native_sort))]
    {
        let mut indices: Vec<_> = (0..keys.len()).collect();
        crate::platform::order::host().sort(&mut indices, |&a, &b| keys[a] < keys[b]);
        Ok(indices)
    }
}

/// The collation keys supply a permutation of the snapshot. XML and
/// cover numbers follow the output position. Diagnostics refer back to
/// the original song in the snapshot, even for equal sort keys.
pub fn export_ordered(
    folder: &[u8],
    songs: &[ExportSong],
    order: &[usize],
) -> io::Result<Vec<CoverError>> {
    let mut seen = vec![false; songs.len()];
    if order.len() != songs.len()
        || order
            .iter()
            .any(|&i| i >= songs.len() || std::mem::replace(&mut seen[i], true))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid song list order",
        ));
    }
    write_rows(folder, order.iter().map(|&i| (i, &songs[i])))
}

fn write_rows<'a>(
    folder: &[u8],
    songs: impl ExactSizeIterator<Item = (usize, &'a ExportSong)>,
) -> io::Result<Vec<CoverError>> {
    let dir = path(folder)?;
    fs::create_dir_all(dir.join("covers"))?;
    let file = dir.join("songlist.xml");
    let mut errors = Vec::new();
    replace_file(&file, |out| {
        writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
        if songs.len() == 0 {
            return writeln!(out, "<songlist size=\"0\"/>");
        }
        writeln!(out, "<songlist size=\"{}\">", songs.len())?;
        for (index, (source, song)) in songs.enumerate() {
            writeln!(out, "  <song num=\"{}\">\n    <collate>", index + 1)?;
            element(out, "      ", "artist", &song.artist_key)?;
            element(out, "      ", "title", &song.title_key)?;
            writeln!(out, "    </collate>")?;
            element(out, "    ", "artist", &song.artist)?;
            element(out, "    ", "title", &song.title)?;
            if !song.cover.is_empty() {
                match path(&song.cover).and_then(|target| cover_link(&target, index + 1)) {
                    Ok(Some(link)) => element(out, "    ", "cover", &link)?,
                    Ok(None) => {}
                    Err(e) => errors.push(CoverError {
                        index: source,
                        message: e.to_string(),
                    }),
                }
            }
            writeln!(out, "  </song>")?;
        }
        writeln!(out, "</songlist>")
    })?;
    Ok(errors)
}

#[test]
#[cfg(performous_bridge)]
fn export_preserves_equal_artist_order_and_retries_long_collation_keys() {
    use crate::platform::reference::ffi::{SortKey, native_order};
    let names = ["Ana", "B", "a", "ABC", "A", "B", "C", "Ana"];
    let rows: Vec<_> = names
        .iter()
        .cycle()
        .take(129)
        .map(|name| ExportSong {
            artist_key: (*name).into(),
            ..Default::default()
        })
        .collect();
    let keys: Vec<_> = rows
        .iter()
        .map(|row| SortKey {
            bytes: row.artist_key.to_lowercase().into_bytes(),
        })
        .collect();
    let mut retries = 0;
    let sorted = artist_order(&rows, |text, bytes| {
        let needed = 32 + text.len();
        if bytes.len() < needed {
            retries += 1;
        } else {
            bytes[..32].fill(42);
            bytes[32..].copy_from_slice(text.to_lowercase().as_bytes());
        }
        Ok(needed as i32)
    })
    .unwrap();
    assert_eq!(retries, rows.len());
    assert_eq!(sorted, native_order(&keys).unwrap());
    assert!(artist_order(&rows, |_, _| Ok(0)).is_err());
    assert!(artist_order(&rows, |_, bytes| Ok(bytes.len() as i32 + 1)).is_err());
}
