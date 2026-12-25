//! Only the loading thread owns the cache index. The UI can retain live songs
//! from an earlier scan until it is ready to switch to the new snapshot.
use super::{
    Cached, Event, Progress, native_path,
    types::{Chart, Header, LoadPass, ParseReport, Text},
};
use crate::{
    assets::types::Name,
    logging::{
        record,
        types::{Level, System},
    },
    profiler::Profile,
};
use std::{io, path::Path, time::Instant};

fn fresh_chart(path: &Path, random_index: i32) -> io::Result<Chart> {
    // The folder is stored in the cache and used as a media base. A
    // configured trailing dot must survive the directory scan.
    let mut chart = super::empty_chart(random_index);
    chart.folder = crate::platform::paths::folder_parent(path)?.to_owned();
    chart.filename = path.to_owned();
    Ok(chart)
}

impl Chart {
    // Capture before the browser can update a newly published chart. A
    // repeated root calls this again under the browser lock with the live
    // chart, so preview edits are included. Invalid JSON text must never
    // prevent the song itself from becoming playable.
    fn cache_for_scan(&self, headers: &mut Vec<Header>) {
        self.capture_header(headers, cache_warning);
    }

    fn capture_header(
        &self,
        headers: &mut Vec<Header>,
        warn: impl FnOnce(&[u8], std::str::Utf8Error),
    ) {
        match self.cache_header() {
            Ok(header) => headers.push(header),
            Err(error) => warn(self.filename_bytes(), error),
        }
    }
}

fn cache_warning(filename: &[u8], message: std::str::Utf8Error) {
    let path = crate::assets::locations().label_bytes(filename);
    report(
        System::SongCache,
        Level::Warning,
        "Skipping cache entry for ",
        path.as_deref().unwrap_or(filename),
        &format!(": {message}"),
    );
}

fn parse_warning(path: &[u8], line: u32, reason: &str) -> Vec<u8> {
    let location = if line == 0 {
        String::new()
    } else {
        format!(", line={line}")
    };
    [
        b"Error parsing songfile=".as_slice(),
        path,
        location.as_bytes(),
        b":\n",
        super::diagnostics::CONTINUE.as_bytes(),
        reason.as_bytes(),
    ]
    .concat()
}

trait Host {
    fn display_path(&self, path: &[u8]) -> io::Result<Vec<u8>>;
    fn write_time(&self, path: &Path) -> io::Result<i64>;
    fn publish_file(
        &mut self,
        path: &Path,
        cached: Option<&mut Cached>,
        headers: &mut Vec<Header>,
    ) -> io::Result<bool>;
    fn export_list(&mut self) -> io::Result<()>;
}

struct DesktopScan<'a> {
    progress: &'a Progress,
    index: &'a crate::catalog::SongIndex,
    export: &'a [u8],
    paths: crate::assets::LogPaths,
}

impl<'a> DesktopScan<'a> {
    fn new(progress: &'a Progress, index: &'a crate::catalog::SongIndex, export: &'a [u8]) -> Self {
        Self {
            progress,
            index,
            export,
            paths: crate::assets::LogPaths::new(&crate::assets::locations().base),
        }
    }

    fn publish(&mut self, chart: &crate::library::Song) -> io::Result<()> {
        // Keep filesystem work on the scanner. A transient label error must
        // not prevent publication, and a later search can retry it.
        let _ = chart.read().search_folder(&mut self.paths);
        let id = self
            .index
            .link(chart.clone(), &Text)
            .map_err(io::Error::other)?;
        self.progress.songs().publish(id, chart.clone());
        Ok(())
    }
}

impl Host for DesktopScan<'_> {
    fn display_path(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        crate::assets::locations().label_bytes(path)
    }

    fn write_time(&self, path: &Path) -> io::Result<i64> {
        super::file_clock::write_time(path)
    }

    fn publish_file(
        &mut self,
        path: &Path,
        cached: Option<&mut Cached>,
        headers: &mut Vec<Header>,
    ) -> io::Result<bool> {
        if let Some(row) = cached {
            match row {
                Cached::Stale => unreachable!("a stale file always needs a new header"),
                Cached::Live { chart, .. } => {
                    // Preview edits on an earlier visit belong in this copy.
                    let _guard = self.progress.lock_browser();
                    chart.read().cache_for_scan(headers);
                    self.publish(chart)?;
                }
                Cached::Saved {
                    header,
                    random_index,
                } => {
                    let chart = header
                        .restore_chart(*random_index, &Text)
                        .map_err(io::Error::other)?;
                    let mtime = header.mtime;
                    let update = chart
                        .cache_update()
                        .map_err(|error| cache_warning(chart.filename_bytes(), error));
                    let live = crate::library::Song::new(chart);
                    let result = self.publish(&live);
                    if let Ok(update) = update {
                        // A failed link still contributes a cache row. Retain
                        // the original so another root can retry the restore.
                        let base = if result.is_ok() {
                            std::mem::take(header.as_mut())
                        } else {
                            header.as_ref().clone()
                        };
                        headers.push(update(base));
                    }
                    result?;
                    *row = Cached::Live { chart: live, mtime };
                }
            }
            return Ok(true);
        }
        let mut chart = fresh_chart(path, fastrand::i32(0..))?;
        let mut report = ParseReport::default();
        if let Err(error) = chart.update_chart(&Text, LoadPass::Header, &mut report) {
            if report.platform_error {
                return Err(io::Error::other(error));
            }
            let label = Host::display_path(self, path.as_os_str().as_encoded_bytes())?;
            record(
                System::Songs,
                Level::Warning,
                &parse_warning(&label, report.line, &error),
            );
            return Ok(false);
        }
        chart.cache_for_scan(headers);
        self.publish(&crate::library::Song::new(chart))?;
        Ok(true)
    }

    fn export_list(&mut self) -> io::Result<()> {
        if self.export.is_empty() {
            return Ok(());
        }
        let rows = self.progress.songs().snapshot();
        let (collator, metadata) = {
            // The UI can replace both the collator and chart fields. Keep
            // conversion, sorting and filesystem work outside the UI lock.
            let _guard = self.progress.lock_browser();
            let collator = crate::collation::copy_collator().map_err(io::Error::other)?;
            let metadata = rows
                .iter()
                .map(|row| row.song.read().export_row().map_err(io::Error::other))
                .collect::<io::Result<Vec<_>>>()?;
            (collator, metadata)
        };
        let order = super::export::artist_order(&metadata, move |text, bytes| {
            collator
                .artist_key(&text.encode_utf16().collect::<Vec<_>>(), bytes)
                .map_err(io::Error::other)
        })?;
        for error in super::export_ordered(self.export, &metadata, &order)? {
            let _guard = self.progress.lock_browser();
            let chart = rows[error.index].song.read();
            report(
                System::Songs,
                Level::Error,
                &format!(
                    "Error setting cover image for song={}(",
                    chart.info.description()
                ),
                &self.display_path(chart.folder_bytes())?,
                &format!("). Exception={}", error.message),
            );
        }
        Ok(())
    }
}

// Directory names in log messages can contain non-UTF-8 bytes.
fn report(system: System, level: Level, prefix: &str, path: &[u8], suffix: &str) {
    record(
        system,
        level,
        &[prefix.as_bytes(), path, suffix.as_bytes()].concat(),
    );
}

impl Cached {
    fn reusable(&self, current: i64) -> bool {
        if current == 0 || current != self.mtime() {
            return false;
        }
        // Repeated roots share a live chart already checked on this scan.
        let Self::Saved { header, .. } = self else {
            return true;
        };
        // Discovery can also change when every cached file still exists.
        if !header.folder.is_empty()
            && super::media::media_fingerprint(Path::new(&header.folder)).ok()
                != Some(header.media_fingerprint)
        {
            return false;
        }
        // Reparse if a companion disappeared. Only the original chart
        // distinguishes explicit paths from automatically discovered ones.
        header
            .music
            .iter()
            .chain([
                &header.midi,
                &header.cover,
                &header.background,
                &header.video,
            ])
            .all(|file| file.is_empty() || Path::new(file).is_file())
    }
}

// A stale entry stays in the index so duplicate roots still compare the
// original timestamp. Only an unchanged chart may reuse a live song.
fn visit(
    host: &mut impl Host,
    entry: &Event,
    cached: Option<&mut Cached>,
    headers: &mut Vec<Header>,
) -> io::Result<bool> {
    let path = match entry {
        Event::DepthLimit(path) => {
            report(
                System::Songs,
                Level::Info,
                ">>> Not scanning for songs on ",
                &host.display_path(path.as_os_str().as_encoded_bytes())?,
                ", maximum depth reached (possibly due to cyclic symlinks.)",
            );
            return Ok(false);
        }
        Event::Ignored(path) => {
            let name = path.file_name().unwrap_or_default();
            report(
                System::Songs,
                Level::Debug,
                "Ignoring metadata/backup file ",
                &host.display_path(name.as_encoded_bytes())?,
                "",
            );
            return Ok(false);
        }
        Event::File(path) => path,
        Event::Continue => return Ok(false),
    };
    match cached {
        Some(row) => {
            // Even a zero timestamp requires a stat. A file may have
            // disappeared between directory enumeration and this visit.
            if row.reusable(host.write_time(path)?) {
                return host.publish_file(path, Some(row), headers);
            }
            report(
                System::Songs,
                Level::Info,
                "Song=",
                &host.display_path(path.as_os_str().as_encoded_bytes())?,
                " or its media changed on disk, re-reading.",
            );
        }
        None => {
            report(
                System::Songs,
                Level::Info,
                "Found song=",
                &host.display_path(path.as_os_str().as_encoded_bytes())?,
                ", which was not present in the cache.",
            );
        }
    }
    host.publish_file(path, None, headers)
}

pub(super) fn run_scan(
    request: &mut super::Reload,
    index: &crate::catalog::SongIndex,
    export: &[u8],
) {
    if let Err(error) = request.scan(index, export) {
        record(
            System::Songs,
            Level::Error,
            format!("Song loader error: {error}").as_bytes(),
        );
    }
}

impl super::Reload {
    fn scan(&mut self, index: &crate::catalog::SongIndex, export: &[u8]) -> io::Result<()> {
        let state = &self.state;
        state.songs().clear();
        state.song_roots().clear();
        // Windows configuration strings use the native narrow encoding.
        // Convert them only on the worker, before expanding DATADIR and ~.
        #[cfg(windows)]
        for folder in &mut self.folders {
            if let std::borrow::Cow::Owned(bytes) = crate::assets::path_bytes(&folder.bytes)? {
                folder.bytes = bytes;
            }
        }
        let folders = crate::assets::installation()?.song_folders(&self.folders, &[])?;
        *state.song_roots() = folders
            .iter()
            .filter_map(|root| dunce::canonicalize(native_path(&root.bytes).ok()?).ok())
            .collect();
        let cache = crate::assets::locations().cache.join("songs.json");
        let mut visitor = DesktopScan::new(state, index, export);
        state.load(&cache, &folders, &mut visitor, || fastrand::i32(0..))
    }
}

impl Progress {
    fn load(
        &self,
        cache: &Path,
        folders: &[Name],
        host: &mut impl Host,
        random: impl FnMut() -> i32,
    ) -> io::Result<()> {
        const NEXT_LINE: &str = "\n             └---";
        record(
            System::SongCache,
            Level::Notice,
            b"Reading song cache file...",
        );
        let start = Instant::now();
        let mut profile = Profile::default();
        let cache_name = || host.display_path(cache.as_os_str().as_encoded_bytes());
        let rows = match super::cache::read_rows(cache, || self.running()) {
            _ if !self.running() => return Ok(()),
            Ok((rows, skipped)) => {
                if skipped != 0 {
                    report(
                        System::SongCache,
                        Level::Warning,
                        &format!("Ignoring {skipped} invalid entries in "),
                        &cache_name()?,
                        "",
                    );
                }
                rows
            }
            Err(error) => {
                report(
                    System::SongCache,
                    Level::Warning,
                    "Cannot read ",
                    &cache_name()?,
                    &format!(". Rebuilding cache: {error}"),
                );
                Default::default()
            }
        };
        let mut index = self.index_rows(rows.into_iter(), random);
        profile.checkpoint("load-cache", start.elapsed().as_nanos() as i64);
        record(System::SongCache, Level::Notice, b"Finished reading the song cache. Will now check songs on disk to update it if necessary.");

        let mut total = 0usize;
        for folder in folders {
            if !self.running() {
                break;
            }
            let root = &folder.bytes;
            let name = host.display_path(root)?;
            let mut count = 0usize;
            let root = native_path(root)?;
            let result = match root.metadata() {
                Ok(meta) if meta.is_dir() => {
                    // A chart can disappear after enumeration. Keep its failure
                    // local to that entry, including on a cache hit.
                    if let Err(error) = index.walk(root, self, |entry, cached, rows| {
                        match visit(host, entry, cached, rows) {
                            Ok(loaded) => count += usize::from(loaded),
                            Err(error) => record(
                                System::Songs,
                                Level::Warning,
                                format!("Skipping {entry:?}: {error}").as_bytes(),
                            ),
                        }
                        Ok(())
                    }) {
                        report(
                            System::Songs,
                            Level::Error,
                            "Error accessing ",
                            &name,
                            &format!(". Exception={error}"),
                        );
                    }
                    Ok(())
                }
                Err(error)
                    if !matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                    ) =>
                {
                    Err(error)
                }
                _ => {
                    report(
                        System::Songs,
                        Level::Info,
                        "Not scanning directory=",
                        &name,
                        " (no such directory).",
                    );
                    continue;
                }
            };
            total += count;
            if let Err(error) = result {
                report(
                    System::Songs,
                    Level::Error,
                    "Scanning directory=",
                    &name,
                    &format!(".{NEXT_LINE}Error scanning folder. Exception={error}"),
                );
            } else if count > 0 && self.running() {
                report(
                    System::Songs,
                    Level::Info,
                    "Scanning directory=",
                    &name,
                    &format!(".{NEXT_LINE}Loaded {count} songs."),
                );
            }
        }
        profile.checkpoint("build-list", start.elapsed().as_nanos() as i64);

        // A cancelled scan cannot replace the previous complete cache.
        let result = if self.running() {
            host.export_list().and_then(|()| {
                record(
                    System::Songs,
                    Level::Notice,
                    format!("Done. Loaded {total} songs.").as_bytes(),
                );
                index.save(cache, self)?;
                if self.running() {
                    record(System::Songs, Level::Notice, b"Done updating cache.");
                }
                Ok(())
            })
        } else {
            Ok(())
        };
        crate::logging::record_message(
            System::Profiler,
            Level::Debug,
            profile.report("songloader"),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        assets::roots,
        library::{progress, read_cache},
    };
    use std::{fs, path::PathBuf};

    struct Reader<'a> {
        state: &'a Progress,
        stop: bool,
        rows: usize,
        exported: bool,
    }

    impl Host for Reader<'_> {
        fn display_path(&self, root: &[u8]) -> io::Result<Vec<u8>> {
            Ok(root.to_vec())
        }

        fn write_time(&self, path: &Path) -> io::Result<i64> {
            if path == Path::new("removed.txt") {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(42)
        }

        fn publish_file(
            &mut self,
            path: &Path,
            cached: Option<&mut Cached>,
            headers: &mut Vec<Header>,
        ) -> io::Result<bool> {
            self.rows += 1;
            if self.stop {
                assert!(matches!(
                    cached,
                    Some(Cached::Saved {
                        random_index: 7,
                        ..
                    })
                ));
                self.state.cancel();
            } else {
                assert!(cached.is_none());
            }
            headers.push(Header {
                filename: path.to_str().unwrap().into(),
                mtime: 42,
                ..Header::default()
            });
            Ok(true)
        }

        fn export_list(&mut self) -> io::Result<()> {
            self.exported = true;
            Ok(())
        }
    }

    #[test]
    fn restored_chart_moves_paths_and_metadata_but_recomputes_all_derived_fields() {
        let mut saved = Header {
            filename: "曲/a.txt".into(),
            folder: "曲".into(),
            duration: 123.25,
            preview_start: 4.5,
            mtime: -42,
            has_bpm: true,
            bpm: 142.6251,
            vocals: 2,
            drums: true,
            keyboard: true,
            dance: true,
            by_title: "obsolete".into(),
            ..Default::default()
        };
        saved.info.title = "Evening".into();
        saved.info.artist = "Example".into();
        saved.music[2] = "曲/Backing.ogg".into();
        let mut chart = saved.restore(4);
        chart.collate(b"Example", b"Evening", saved.filename.as_bytes());
        let reference = chart.cache_header().unwrap();
        let filename = saved.filename.as_ptr();
        let title = saved.info.title.as_ptr();
        let track = saved.music[2].as_ptr();
        let next = chart.cache_update().unwrap()(saved);
        assert_eq!(
            serde_json::to_vec(&super::super::cache::CacheRow(&next)).unwrap(),
            serde_json::to_vec(&super::super::cache::CacheRow(&reference)).unwrap()
        );
        assert_eq!(next.duration, 0.);
        assert_eq!(next.filename.as_ptr(), filename);
        assert_eq!(next.info.title.as_ptr(), title);
        assert_eq!(next.music[2].as_ptr(), track);
    }

    #[test]
    fn cache_tracks_live_changes_and_skips_only_the_unrepresentable_row() {
        let mut rows = Vec::new();
        let mut chart = fresh_chart(Path::new("songs/artist/song.txt"), 18).unwrap();
        chart.info.title = "Original".into();
        chart.capture_header(&mut rows, |_, _| panic!("valid chart"));
        chart.info.title = "Updated".into();
        chart.capture_header(&mut rows, |_, _| panic!("valid update"));
        #[cfg(unix)]
        {
            chart.filename = crate::library::path(b"songs/artist/\xff.txt").unwrap();
            let mut warning = None;
            chart.capture_header(&mut rows, |name, error| {
                warning = Some((name.to_owned(), error.valid_up_to()));
            });
            assert_eq!(warning, Some((chart.filename_bytes().to_vec(), 13)));
        }
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].info.title, "Original");
        assert_eq!(rows[1].info.title, "Updated");
        assert_eq!(chart.info.title, "Updated");
    }

    #[test]
    fn header_load_keeps_the_native_path_and_takes_one_random_index() {
        let path = b"Music/Zo\xc3\xab/song.txt";
        let chart = fresh_chart(native_path(path).unwrap(), -78).unwrap();
        assert_eq!(chart.random_index, -78);
        assert_eq!(chart.folder_bytes(), b"Music/Zo\xc3\xab");
        assert_eq!(chart.filename_bytes(), path);
        let dotted = fresh_chart(Path::new("Music/Album/./song.txt"), 12).unwrap();
        assert_eq!(dotted.folder_bytes(), b"Music/Album/.");
        assert_eq!(dotted.filename_bytes(), b"Music/Album/./song.txt");
        assert_eq!(dotted.cache_header().unwrap().folder, "Music/Album/.");
        #[cfg(unix)]
        {
            let chart = fresh_chart(native_path(b"/a/\xff/song.ini").unwrap(), 15).unwrap();
            assert_eq!(chart.folder_bytes(), b"/a/\xff");
            assert_eq!(chart.filename_bytes(), b"/a/\xff/song.ini");
        }
    }

    #[test]
    fn bad_chart_reports_the_parse_line_but_an_open_failure_omits_it() {
        let message = parse_warning(b"Music/\xfe.txt", 7, "Bad note");
        assert_eq!(
            message,
            [
                b"Error parsing songfile=Music/\xfe.txt, line=7:\n".as_slice(),
                "             └---Bad note".as_bytes()
            ]
            .concat()
        );
        assert_eq!(
            parse_warning(b"x.txt", 0, "Missing"),
            "Error parsing songfile=x.txt:\n             └---Missing".as_bytes()
        );
    }

    #[test]
    fn zero_time_duplicates_replace_the_header_but_still_take_their_random_index() {
        let state = progress();
        assert!(state.start());
        let mut draws = 0;
        let mut cache = super::super::types::Cache::default();
        for mtime in [42, 0] {
            cache.songs.push(Header {
                filename: "old.txt".into(),
                info: crate::charts::types::SongInfo {
                    title: "Not reusable".into(),
                    ..Default::default()
                },
                mtime,
                ..Default::default()
            });
        }
        let scan = state.index_cache(cache, || {
            draws += 1;
            draws
        });
        assert_eq!(draws, 2);
        assert!(matches!(scan.lookup(b"old.txt"), Some(Cached::Stale)));
    }

    #[test]
    fn cached_file_removed_during_a_scan_reports_the_error_even_for_zero_mtime() {
        let state = progress();
        let mut reader = Reader {
            state: &state,
            stop: false,
            rows: 0,
            exported: false,
        };
        let file = Event::File("removed.txt".into());
        let mut headers = Vec::new();
        for mtime in [0, 41, 42] {
            let mut cached = Cached::Saved {
                header: Box::new(Header {
                    mtime,
                    ..Default::default()
                }),
                random_index: 7,
            };
            let result = visit(&mut reader, &file, Some(&mut cached), &mut headers);
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
        }
        assert!(headers.is_empty());
        assert_eq!(reader.rows, 0);
    }

    #[test]
    fn only_a_matching_nonzero_timestamp_reuses_a_cached_song() {
        let state = progress();
        let mut reader = Reader {
            state: &state,
            stop: false,
            rows: 0,
            exported: false,
        };
        let file = Event::File("chart.txt".into());
        let mut headers = Vec::new();
        for mtime in [0, 41, 42] {
            let mut cached = Cached::Saved {
                header: Box::new(Header {
                    mtime,
                    ..Default::default()
                }),
                random_index: 7,
            };
            reader.stop = mtime == 42;
            assert!(visit(&mut reader, &file, Some(&mut cached), &mut headers).unwrap());
            assert_eq!(cached.mtime(), mtime);
        }
        assert_eq!(headers.len(), 3);
        for event in [Event::DepthLimit, Event::Ignored] {
            let item = event("folder/._backup.txt".into());
            assert!(!visit(&mut reader, &item, None, &mut headers).unwrap());
        }
        assert_eq!(reader.rows, 3);
        assert_eq!(headers.len(), 3);
    }

    #[test]
    fn unchanged_chart_reuses_the_header_written_by_the_first_scan() {
        crate::settings::install_catalog_test_settings();
        let root = std::env::temp_dir().join(format!("performous-cached-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("song.txt");
        fs::write(
            &path,
            "#TITLE:Song\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n",
        )
        .unwrap();
        fs::write(root.join("song.ogg"), "").unwrap();
        let mut chart = fresh_chart(&path, 1).unwrap();
        chart
            .update_chart(&Text, LoadPass::Header, &mut ParseReport::default())
            .unwrap();
        let mut headers = Vec::new();
        chart.cache_for_scan(&mut headers);
        let file = root.join("songs.json");
        crate::library::save_cache(&file, headers).unwrap();
        let mut refresh = crate::library::refresh(1);
        refresh.remember(read_cache(file).unwrap().songs.pop().unwrap(), 7);
        let cached = refresh.lookup(chart.filename_bytes()).unwrap();
        let expected = crate::library::file_clock::write_time(&path).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(cached.mtime(), expected);
        assert!(matches!(cached, Cached::Saved { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn search_keeps_the_scanned_folder_until_the_next_scan() {
        use std::os::unix::fs::symlink;
        crate::settings::install_catalog_test_settings();
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("songs");
        let file = link.join("song.txt");
        let first = dir.path().join("original");
        let second = dir.path().join("replacement");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        symlink(&first, &link).unwrap();

        let scan = || {
            let song = crate::library::Song::new(fresh_chart(&file, 1).unwrap());
            DesktopScan::new(&progress(), &crate::catalog::SongIndex::default(), &[])
                .publish(&song)
                .unwrap();
            song
        };
        let original = scan();
        fs::remove_file(&link).unwrap();
        symlink(&second, &link).unwrap();
        let mut paths = crate::assets::LogPaths::new(&crate::assets::locations().base);
        assert_eq!(
            original.read().search_folder(&mut paths).unwrap(),
            paths
                .label(first.as_os_str().as_encoded_bytes())
                .unwrap()
                .as_ref()
        );
        assert_eq!(
            scan().read().search_folder(&mut paths).unwrap(),
            paths
                .label(second.as_os_str().as_encoded_bytes())
                .unwrap()
                .as_ref()
        );
    }

    #[cfg(unix)]
    #[test]
    fn dangling_chart_link_does_not_hide_later_songs() {
        crate::settings::install_catalog_test_settings();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("songs");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("song.ogg"), "").unwrap();
        // Keep directory order stable and make the first link dangling,
        // regardless of the filesystem's iteration order.
        for name in ["a.txt", "b.txt"] {
            std::os::unix::fs::symlink(dir.path().join(name), root.join(name)).unwrap();
        }
        let last = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .filter(|name| name != "song.ogg")
            .last()
            .unwrap();
        fs::write(
            dir.path().join(last),
            "#TITLE:Song\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n",
        )
        .unwrap();
        let state = progress();
        assert!(state.start());
        let index = crate::catalog::SongIndex::default();
        let mut host = DesktopScan::new(&state, &index, &[]);
        let cache = dir.path().join("songs.json");
        let roots = [Name {
            bytes: root.as_os_str().as_encoded_bytes().to_vec(),
        }];
        state.load(&cache, &roots, &mut host, || 1).unwrap();
        assert_eq!(state.songs().count(), 1);
        assert_eq!(read_cache(cache).unwrap().songs.len(), 1);
    }

    #[test]
    fn rescan_discovers_new_companions_without_a_chart_edit() {
        crate::settings::install_catalog_test_settings();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("song");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("song.txt");
        fs::write(
            &path,
            "#TITLE:Song\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n",
        )
        .unwrap();
        fs::write(folder.join("song.ogg"), "").unwrap();
        let mut chart = fresh_chart(&path, 1).unwrap();
        chart
            .update_chart(&Text, LoadPass::Header, &mut ParseReport::default())
            .unwrap();
        let cache = dir.path().join("songs.json");
        crate::library::save_cache(&cache, vec![chart.cache_header().unwrap()]).unwrap();
        let mut row = Cached::Saved {
            header: Box::new(read_cache(cache).unwrap().songs.pop().unwrap()),
            random_index: 7,
        };
        assert!(row.reusable(chart.mtime));
        for file in ["cover.jpg", "video.mp4", "vocals.ogg"] {
            fs::write(folder.join(file), "").unwrap();
        }
        let state = progress();
        let index = crate::catalog::SongIndex::default();
        let mut host = DesktopScan::new(&state, &index, &[]);
        let mut saved = Vec::new();
        assert!(visit(&mut host, &Event::File(path), Some(&mut row), &mut saved).unwrap());
        let next = saved[0].restore(2);
        for (file, actual) in [
            ("cover.jpg", next.cover.bytes.as_slice()),
            ("video.mp4", &next.video.bytes),
            ("vocals.ogg", next.music.track("Vocals")),
        ] {
            assert_eq!(actual, folder.join(file).as_os_str().as_encoded_bytes());
        }
    }

    #[test]
    fn rescan_rediscovers_replaced_audio_without_a_chart_edit() {
        crate::settings::install_catalog_test_settings();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.xml");
        fs::write(
            &path,
            r#"<?xml version="1.0"?>
<MELODY Resolution="Semiquaver" Tempo="120">
<!--Artist: Band--><!--Title: Song-->
</MELODY>"#,
        )
        .unwrap();
        let original = dir.path().join("song.ogg");
        let replacement = dir.path().join("song.mp3");
        fs::write(&original, "").unwrap();
        let mut chart = fresh_chart(&path, 1).unwrap();
        chart
            .update_chart(&Text, LoadPass::Header, &mut ParseReport::default())
            .unwrap();
        assert_eq!(
            chart.music.backing_audio(),
            original.as_os_str().as_encoded_bytes()
        );
        let mut row = Cached::Saved {
            header: Box::new(chart.cache_header().unwrap()),
            random_index: 7,
        };
        fs::rename(original, &replacement).unwrap();

        let state = progress();
        let index = crate::catalog::SongIndex::default();
        let mut host = DesktopScan::new(&state, &index, &[]);
        let mut saved = Vec::new();
        assert!(visit(&mut host, &Event::File(path), Some(&mut row), &mut saved).unwrap());
        let expected = replacement.as_os_str().as_encoded_bytes();
        assert_eq!(
            state.songs().snapshot()[0]
                .song
                .read()
                .music
                .backing_audio(),
            expected
        );
        assert_eq!(saved[0].restore(2).music.backing_audio(), expected);
    }

    #[test]
    fn rebuilds_corrupt_cache_then_preserves_it_on_cancelled_rescan() {
        let root = std::env::temp_dir().join(format!("performous-refresh-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _dir = Clean(root.clone());
        fs::write(root.join("song.txt"), "").unwrap();
        let cache = root.join("songs.json");
        fs::write(&cache, "[invalid").unwrap();
        let paths = roots(&root, vec![root.clone().into()]).unwrap();
        let folders = paths
            .song_folders(
                &[root.join("missing").into(), PathBuf::from("DATADIR").into()],
                &[PathBuf::from("~").into()],
            )
            .unwrap();
        let state = progress();
        for stop in [false, true] {
            assert!(state.start());
            let mut reader = Reader {
                state: &state,
                stop,
                rows: 0,
                exported: false,
            };
            state.load(&cache, &folders, &mut reader, || 7).unwrap();
            state.finish();
            assert_eq!(reader.rows, if stop { 1 } else { 2 });
            assert_eq!(reader.exported, !stop);
            assert_eq!(state.take_notice(), !stop);
            assert_eq!(read_cache(&cache).unwrap().songs.len(), 2);
        }
    }
}
