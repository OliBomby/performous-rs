//! Store chart filenames in queue order. Only the library can supply live
//! songs, so a cache entry never causes an arbitrary file to be opened.
use super::Entry;
use crate::{
    library::{Song, Store, types::LoadStatus},
    logging::{
        record_message,
        types::{Level, System},
    },
};
use std::{collections::HashMap, fs, io, path::Path};

// Unix chart names need not be UTF-8. Keep ordinary paths human-readable.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(super) enum Filename {
    Text(String),
    Bytes(Vec<u8>),
}

impl Filename {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes,
        }
    }
}

// Keep reading and writing bare filenames for anonymous requests.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(super) enum CachedEntry {
    Anonymous(Filename),
    Named {
        filename: Filename,
        requested_by: String,
    },
}

impl CachedEntry {
    fn filename(&self) -> &[u8] {
        match self {
            Self::Anonymous(file) | Self::Named { filename: file, .. } => file.bytes(),
        }
    }
}

fn warn(action: &str, error: impl std::fmt::Display) {
    record_message(
        System::SongCache,
        Level::Warning,
        format!("Could not {action} playlist cache: {error}"),
    );
}

pub(super) fn load(path: &Path) -> Vec<CachedEntry> {
    match fs::read(path) {
        Ok(data) => match serde_json::from_slice(&data) {
            Ok(paths) => return paths,
            Err(error) => warn("parse", error),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => warn("read", error),
    }
    Vec::new()
}

pub(super) fn resolve(paths: &[CachedEntry], library: &Store) -> Vec<(Song, Option<String>)> {
    let mut wanted: HashMap<_, _> = paths.iter().map(|path| (path.filename(), None)).collect();
    let rows = library.snapshot();
    for row in rows.iter() {
        let chart = row.song.read();
        if chart.status != LoadStatus::ParserError
            && let Some(slot) = wanted.get_mut(chart.filename_bytes())
        {
            *slot = Some(&row.song);
        }
    }
    paths
        .iter()
        .filter_map(|entry| {
            let song = wanted[entry.filename()]?;
            let name = match entry {
                CachedEntry::Anonymous(_) => None,
                CachedEntry::Named { requested_by, .. } => Some(requested_by.clone()),
            };
            Some((song.clone(), name))
        })
        .collect()
}

pub(super) fn save(path: &Path, pending: &[CachedEntry], songs: &[Entry]) {
    if pending.is_empty() && songs.is_empty() {
        remove(path);
        return;
    }
    let mut paths = Vec::with_capacity(pending.len() + songs.len());
    paths.extend_from_slice(pending);
    paths.extend(songs.iter().map(|row| {
        let bytes = row.song.read().filename_bytes().to_vec();
        let filename = match String::from_utf8(bytes) {
            Ok(text) => Filename::Text(text),
            Err(error) => Filename::Bytes(error.into_bytes()),
        };
        match &row.requested_by {
            Some(name) => CachedEntry::Named {
                filename,
                requested_by: name.clone(),
            },
            None => CachedEntry::Anonymous(filename),
        }
    }));
    if let Err(error) = crate::output::replace_cache(path, |out| {
        serde_json::to_writer(out, &paths)?;
        Ok(())
    }) {
        warn("write", error);
    }
}

pub(super) fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn("remove", error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library::empty_chart, playlist::Queue};

    fn song(filename: &[u8]) -> Song {
        let mut chart = empty_chart(0);
        chart.filename = crate::library::path(filename).unwrap();
        Song::new(chart)
    }

    fn order(queue: &Queue) -> Vec<Vec<u8>> {
        queue
            .snapshot()
            .items()
            .iter()
            .map(|row| row.song.read().filename_bytes().to_vec())
            .collect()
    }

    #[test]
    fn restart_recovers_the_remaining_order_with_distinct_duplicate_requests() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Playlist.json");
        let a = b"one/chart.txt";
        #[cfg(unix)]
        let b = b"two/\xff.txt";
        #[cfg(not(unix))]
        let b = b"two/b.txt";
        {
            let queue = Queue::cached(dir.path());
            queue.push_request(song(a), Some("Maya".into()));
            queue.push(song(b));
            queue.push_request(song(a), Some("Jules".into()));
            queue.push(song(b));
            queue.push(song(b));
            let rows = queue.snapshot();
            assert!(queue.move_from(2, 1, Some(rows.items()[2].id)));
            assert!(queue.remove_at(4, Some(rows.items()[4].id)));
            queue.take(2);
            // Dropping the session without a successful exit leaves recovery data.
        }
        let library = Store::default();
        let first = song(a);
        library.publish(0, song(b));
        library.publish(1, first.clone());
        let queue = Queue::cached(dir.path());
        queue.restore(&library);
        queue.restore(&library);
        assert_eq!(order(&queue), [a.as_slice(), a, b]);
        let rows = queue.snapshot();
        assert_eq!(rows.items()[0].song, first);
        assert_eq!(rows.items()[0].requested_by.as_deref(), Some("Maya"));
        assert_eq!(rows.items()[1].requested_by.as_deref(), Some("Jules"));
        assert_eq!(rows.items()[2].requested_by, None);
        assert_ne!(rows.items()[0].id, rows.items()[1].id);
        assert!(file.exists());
        queue.discard_cache();
        assert!(!file.exists());
    }

    #[test]
    fn recovery_keeps_host_songs_confirmed_beyond_the_horizon() {
        let dir = tempfile::tempdir().unwrap();
        let library = Store::default();
        let guest = song(b"guest");
        guest.read().set_cached_duration(600.);
        let host = song(b"host");
        library.publish(0, guest.clone());
        library.publish(1, host.clone());
        {
            let queue = Queue::cached(dir.path());
            queue.push_request(guest.clone(), Some("Maya".into()));
            queue.push_request(guest, Some("Alex".into()));
            queue.push(host);
        }
        let queue = Queue::cached(dir.path());
        queue.restore(&library);
        assert_eq!(order(&queue), [b"guest".as_slice(), b"host", b"guest"]);
        assert_eq!(queue.snapshot().confirmed, 2);
    }

    #[test]
    fn a_phone_edit_from_before_recovery_cannot_target_the_new_first_song() {
        let dir = tempfile::tempdir().unwrap();
        let stale = {
            let queue = Queue::cached(dir.path());
            for name in [b"a", b"b", b"c"] {
                queue.push(song(name));
            }
            let id = queue.snapshot().items()[0].id;
            queue.take(0);
            id
        };
        let library = Store::default();
        library.publish(1, song(b"b"));
        library.publish(2, song(b"c"));
        let queue = Queue::cached(dir.path());
        queue.restore(&library);
        assert!(!queue.move_from(0, 1, Some(stale)));
        assert!(!queue.remove_at(0, Some(stale)));
        assert_eq!(order(&queue), [b"b", b"c"]);

        let current = queue.snapshot().items()[0].id;
        assert!(queue.move_from(0, 1, Some(current)));
        assert!(queue.remove_at(1, Some(current)));
        assert_eq!(order(&queue), [b"c"]);
    }

    #[test]
    fn web_and_menu_edits_each_save_the_new_order() {
        use crate::input::types::{NavButton, NavMenu};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Playlist.json");
        let queue = Queue::cached(dir.path());
        let saved = || serde_json::from_slice::<Vec<String>>(&fs::read(&file).unwrap()).unwrap();
        for name in [b"a", b"b", b"c"] {
            queue.push(song(name));
        }
        assert_eq!(saved(), ["a", "b", "c"]);
        let rows = queue.snapshot();
        assert!(queue.move_from(0, 2, Some(rows.items()[0].id)));
        assert_eq!(saved(), ["b", "c", "a"]);
        assert!(queue.remove_at(1, Some(rows.items()[2].id)));
        assert_eq!(saved(), ["b", "a"]);

        let mut list = crate::playlist::list();
        list.rebuild(
            vec!["B".into(), "A".into(), "More".into()],
            queue.snapshot(),
        );
        queue.dispatch(&mut list, NavButton::Start, NavMenu::None);
        queue.dispatch(&mut list, NavButton::Start, NavMenu::None);
        assert_eq!(saved(), ["a"]);
    }

    #[test]
    fn changes_during_scan_preserve_pending_requests_until_explicitly_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Playlist.json");
        fs::write(&file, r#"["missing","a","broken"]"#).unwrap();
        let library = Store::default();
        let mut broken = song(b"broken");
        broken.edit().status = LoadStatus::ParserError;
        library.publish(2, broken);
        library.publish(3, song(b"a"));
        library.publish(4, song(b"b"));

        Queue::cached(dir.path()).push(song(b"b"));
        let queue = Queue::cached(dir.path());
        queue.push(song(b"a"));
        queue.restore(&library);
        assert_eq!(order(&queue), [b"a", b"b", b"a"]);
        assert!(queue.take_edit());

        let queue = Queue::cached(dir.path());
        queue.clear();
        queue.restore(&library);
        assert!(queue.empty());
        assert!(!file.exists());
    }

    #[test]
    fn corrupt_cache_does_not_prevent_later_edits_or_recover_played_songs() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Playlist.json");
        fs::write(&file, "[").unwrap();
        let queue = Queue::cached(dir.path());
        queue.push(song(b"a"));
        assert_eq!(fs::read_to_string(&file).unwrap(), r#"["a"]"#);
        queue.take(0);
        assert!(!file.exists());
    }
}
