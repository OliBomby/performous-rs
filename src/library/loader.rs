//! Only the loading thread owns the cache index. The UI can retain live songs
//! from an earlier scan until it is ready to switch to the new snapshot.
use super::{
    Entry, Event, Progress,
    ffi::{Cached, Chart, Header, LoadPass, ParseReport, Visitor},
    native_path, read_cache,
};
use crate::{
    assets::ffi::Name,
    logging::{
        ffi::{Level, System},
        record,
    },
    profiler::Profile,
};
use std::{io, path::Path, time::Instant};

fn fresh_chart(path: &[u8], random_index: i32) -> io::Result<Chart> {
    let folder = native_path(path)?.parent().unwrap_or_else(|| Path::new(""));
    let mut chart = super::empty_chart(random_index);
    chart.set_source(folder.as_os_str().as_encoded_bytes(), path);
    Ok(chart)
}

impl Chart {
    // Capture before the browser can update a newly published chart. A
    // repeated root calls this again under the browser lock with the live
    // chart, so preview edits are included. Invalid JSON text must never
    // prevent the song itself from becoming playable.
    pub fn cache_for_scan(&self, headers: &mut Vec<Header>) {
        self.capture_header(headers, |filename, message| {
            let path = crate::assets::locations().label_bytes(filename);
            report(
                System::SONGCACHE,
                Level::Warning,
                "Skipping cache entry for ",
                path.as_deref().unwrap_or(filename),
                &format!(": {message}"),
            );
        });
    }

    fn capture_header(
        &self,
        headers: &mut Vec<Header>,
        warn: impl FnOnce(&[u8], std::str::Utf8Error),
    ) {
        match self.cache_header() {
            Ok(header) => headers.push(header),
            Err(error) => warn(&self.filename, error),
        }
    }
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
    fn write_time(&self, path: &[u8]) -> io::Result<i64>;
    fn publish_file(
        &mut self,
        path: &[u8],
        cached: Option<&mut Cached>,
        headers: &mut Vec<Header>,
    ) -> io::Result<bool>;
    fn export_list(&mut self) -> io::Result<()>;
}

struct DesktopScan<'a> {
    progress: &'a Progress,
    index: &'a crate::catalog::SongIndex,
    export: &'a [u8],
    native: cxx::UniquePtr<Visitor>,
}

impl DesktopScan<'_> {
    fn publish(&self, chart: &cxx::SharedPtr<Chart>) -> io::Result<()> {
        self.index
            .link(chart.clone(), self.native.chart_text().locale())
            .map_err(io::Error::other)?;
        self.progress.songs().publish(chart.clone());
        Ok(())
    }
}

impl Host for DesktopScan<'_> {
    fn display_path(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        crate::assets::locations().label_bytes(path)
    }

    fn write_time(&self, path: &[u8]) -> io::Result<i64> {
        super::file_clock::write_time(path)
    }

    fn publish_file(
        &mut self,
        path: &[u8],
        cached: Option<&mut Cached>,
        headers: &mut Vec<Header>,
    ) -> io::Result<bool> {
        let locale = self.native.chart_text();
        let chart = if let Some(row) = cached.as_deref() {
            if !row.live.is_null() {
                // A second visit must reuse the live object, whose preview
                // position or note state may already have changed in the UI.
                let _guard = self.progress.lock_browser();
                row.live.cache_for_scan(headers);
                self.publish(&row.live)?;
                return Ok(true);
            }
            row.header
                .restore_chart(row.random_index, locale)
                .map_err(io::Error::other)?
        } else {
            let mut chart = fresh_chart(path, crate::platform::random::index())?;
            let mut report = ParseReport::default();
            if let Err(error) = chart.update_chart(locale, LoadPass::Header, &mut report) {
                if report.platform_error {
                    return Err(io::Error::other(error));
                }
                let label = Host::display_path(self, path)?;
                record(
                    System::SONGS,
                    Level::Warning,
                    &parse_warning(&label, report.line, &error),
                );
                return Ok(false);
            }
            chart
        };
        chart.cache_for_scan(headers);
        let live = cxx::SharedPtr::new(chart);
        self.publish(&live)?;
        if let Some(row) = cached {
            row.live = live;
        }
        Ok(true)
    }

    fn export_list(&mut self) -> io::Result<()> {
        if self.export.is_empty() {
            return Ok(());
        }
        let rows = self.progress.songs().snapshot();
        let metadata = {
            // The UI can replace both the collator and chart fields. Keep
            // conversion, sorting and filesystem work outside the UI lock.
            let _guard = self.progress.lock_browser();
            self.native
                .pin_mut()
                .copy_collator()
                .map_err(io::Error::other)?;
            rows.iter()
                .map(|row| row.song.export_row().map_err(io::Error::other))
                .collect::<io::Result<Vec<_>>>()?
        };
        let order = self
            .native
            .export_order(&metadata)
            .map_err(io::Error::other)?;
        for error in super::export_ordered(self.export, &metadata, &order)? {
            let _guard = self.progress.lock_browser();
            let chart = &rows[error.index].song;
            report(
                System::SONGS,
                Level::Error,
                &format!(
                    "Error setting cover image for song={}(",
                    chart.info.description()
                ),
                &self.display_path(&chart.folder)?,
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

// A stale entry stays in the index so duplicate roots still compare the
// original timestamp. Only an unchanged chart may reuse a live song.
fn visit(
    host: &mut impl Host,
    entry: &Entry,
    cached: Option<&mut Cached>,
    headers: &mut Vec<Header>,
) -> io::Result<bool> {
    let path = &entry.path;
    match entry.event {
        Event::DepthLimit => {
            report(
                System::SONGS,
                Level::Info,
                ">>> Not scanning for songs on ",
                &host.display_path(path)?,
                ", maximum depth reached (possibly due to cyclic symlinks.)",
            );
            return Ok(false);
        }
        Event::Ignored => {
            let name = native_path(path)?.file_name().unwrap_or_default();
            report(
                System::SONGS,
                Level::Debug,
                "Ignoring metadata/backup file ",
                &host.display_path(name.as_encoded_bytes())?,
                "",
            );
            return Ok(false);
        }
        Event::File => match cached {
            Some(row) => {
                // Even a zero timestamp requires a stat. A file may have
                // disappeared between directory enumeration and this visit.
                let current = host.write_time(path)?;
                if row.header.mtime != 0 && current == row.header.mtime {
                    return host.publish_file(path, Some(row), headers);
                }
                report(
                    System::SONGS,
                    Level::Info,
                    "Song=",
                    &host.display_path(path)?,
                    " has been modified on disk, re-reading.",
                );
            }
            None => {
                report(
                    System::SONGS,
                    Level::Info,
                    "Found song=",
                    &host.display_path(path)?,
                    ", which was not present in the cache.",
                );
            }
        },
        Event::Error | Event::Continue | Event::Done => return Ok(false),
    };
    host.publish_file(path, None, headers)
}

#[expect(clippy::boxed_local, reason = "CXX transfers the opaque Reload by Box")]
pub(super) fn run_scan(
    mut request: super::Reload,
    index: &crate::catalog::SongIndex,
    export: &[u8],
) {
    if let Err(error) = request.scan(index, export) {
        record(
            System::SONGS,
            Level::Error,
            format!("Song loader error: {error}").as_bytes(),
        );
    }
}

impl super::Reload {
    fn scan(&mut self, index: &crate::catalog::SongIndex, export: &[u8]) -> io::Result<()> {
        let Some(state) = &self.state else {
            return Ok(());
        };
        let native = super::ffi::make_visitor().map_err(io::Error::other)?;
        if native.is_null() {
            return Err(io::Error::other("Missing song loader adapter"));
        }
        state.songs().clear();
        // Windows configuration strings use the native narrow encoding.
        // Convert them only on the worker, before expanding DATADIR and ~.
        #[cfg(windows)]
        for folder in &mut self.folders {
            folder.bytes =
                crate::logging::ffi::native_path(&folder.bytes).map_err(io::Error::other)?;
        }
        let folders = crate::assets::installation()?.song_folders(&self.folders, &[])?;
        let cache = native_path(&crate::assets::locations().cache.bytes)?.join("songs.json");
        let mut visitor = DesktopScan {
            progress: state,
            index,
            export,
            native,
        };
        state.load(
            &cache,
            &folders,
            &mut visitor,
            crate::platform::random::index,
        )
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
            System::SONGCACHE,
            Level::Notice,
            b"Reading song cache file...",
        );
        let start = Instant::now();
        let mut profile = Profile::default();
        let cache_name = || host.display_path(cache.as_os_str().as_encoded_bytes());
        let data = match read_cache(cache) {
            Ok(data) => {
                if data.skipped != 0 {
                    report(
                        System::SONGCACHE,
                        Level::Warning,
                        &format!("Ignoring {} invalid entries in ", data.skipped),
                        &cache_name()?,
                        "",
                    );
                }
                data
            }
            Err(error) => {
                report(
                    System::SONGCACHE,
                    Level::Warning,
                    "Cannot read ",
                    &cache_name()?,
                    &format!(". Rebuilding cache: {error}"),
                );
                Default::default()
            }
        };
        let mut index = self.index_cache(data, random);
        profile.checkpoint("load-cache", start.elapsed().as_nanos() as i64);
        record(System::SONGCACHE, Level::Notice, b"Finished reading the song cache. Will now check songs on disk to update it if necessary.");

        let mut total = 0usize;
        for folder in folders {
            if !self.running() {
                break;
            }
            let root = &folder.bytes;
            let name = host.display_path(root)?;
            let mut count = 0usize;
            let result = match native_path(root)?.metadata() {
                Ok(meta) if meta.is_dir() => {
                    // A platform error ends only this root. Malformed charts
                    // are handled by publish_file and leave the walk running.
                    if let Err(error) = index.walk(root, self, |entry, cached, rows| {
                        if entry.event == Event::Error {
                            return Err(io::Error::other(entry.message.clone()));
                        }
                        count += usize::from(visit(host, entry, cached, rows)?);
                        Ok(())
                    }) {
                        report(
                            System::SONGS,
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
                        System::SONGS,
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
                    System::SONGS,
                    Level::Error,
                    "Scanning directory=",
                    &name,
                    &format!(".{NEXT_LINE}Error scanning folder. Exception={error}"),
                );
            } else if count > 0 && self.running() {
                report(
                    System::SONGS,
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
                    System::SONGS,
                    Level::Notice,
                    format!("Done. Loaded {total} songs.").as_bytes(),
                );
                index.save(cache, self)?;
                record(System::SONGS, Level::Notice, b"Done updating cache.");
                Ok(())
            })
        } else {
            Ok(())
        };
        record(
            System::PROFILER,
            Level::Debug,
            profile.report("songloader").as_bytes(),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{assets::roots, library::progress};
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

        fn write_time(&self, path: &[u8]) -> io::Result<i64> {
            if path == b"removed.txt" {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(42)
        }

        fn publish_file(
            &mut self,
            path: &[u8],
            cached: Option<&mut Cached>,
            headers: &mut Vec<Header>,
        ) -> io::Result<bool> {
            self.rows += 1;
            if self.stop {
                assert_eq!(cached.unwrap().random_index, 7);
                self.state.cancel();
            } else {
                assert!(cached.is_none());
            }
            headers.push(Header {
                filename: String::from_utf8(path.to_vec()).unwrap(),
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
    fn cache_tracks_live_changes_and_skips_only_the_unrepresentable_row() {
        let mut rows = Vec::new();
        let mut chart = fresh_chart(b"songs/artist/song.txt", 18).unwrap();
        chart.info.title = "Original".into();
        chart.capture_header(&mut rows, |_, _| panic!("valid chart"));
        chart.info.title = "Updated".into();
        chart.capture_header(&mut rows, |_, _| panic!("valid update"));
        chart.filename = b"songs/artist/\xff.txt".to_vec();
        let mut warning = None;
        chart.capture_header(&mut rows, |name, error| {
            warning = Some((name.to_owned(), error.valid_up_to()));
        });
        assert_eq!(warning, Some((chart.filename.clone(), 13)));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].info.title, "Original");
        assert_eq!(rows[1].info.title, "Updated");
        assert_eq!(chart.info.title, "Updated");
    }

    #[test]
    fn header_load_keeps_the_native_path_and_takes_one_random_index() {
        let path = b"Music/Zo\xc3\xab/song.txt";
        let chart = fresh_chart(path, -78).unwrap();
        assert_eq!(chart.random_index, -78);
        assert_eq!(chart.folder, b"Music/Zo\xc3\xab");
        assert_eq!(chart.filename, path);
        #[cfg(unix)]
        {
            let chart = fresh_chart(b"/a/\xff/song.ini", 15).unwrap();
            assert_eq!(chart.folder, b"/a/\xff");
            assert_eq!(chart.filename, b"/a/\xff/song.ini");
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
    fn cached_file_removed_during_a_scan_reports_the_error_even_for_zero_mtime() {
        let state = progress();
        let mut reader = Reader {
            state: &state,
            stop: false,
            rows: 0,
            exported: false,
        };
        let mut cached = Cached {
            header: Header::default(),
            random_index: 7,
            live: cxx::SharedPtr::null(),
        };
        let file = Entry {
            event: Event::File,
            path: b"removed.txt".to_vec(),
            message: String::new(),
        };
        let mut headers = Vec::new();
        for mtime in [0, 41, 42] {
            cached.header.mtime = mtime;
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
        let mut cached = Cached {
            header: Header::default(),
            random_index: 7,
            live: cxx::SharedPtr::null(),
        };
        let file = Entry {
            event: Event::File,
            path: b"chart.txt".to_vec(),
            message: String::new(),
        };
        let mut headers = Vec::new();
        for mtime in [0, 41, 42] {
            cached.header.mtime = mtime;
            reader.stop = mtime == 42;
            assert!(visit(&mut reader, &file, Some(&mut cached), &mut headers).unwrap());
            assert_eq!(cached.header.mtime, mtime);
        }
        assert_eq!(headers.len(), 3);
        for event in [Event::DepthLimit, Event::Ignored] {
            let item = Entry {
                event,
                path: b"folder/._backup.txt".to_vec(),
                message: String::new(),
            };
            assert!(!visit(&mut reader, &item, None, &mut headers).unwrap());
        }
        assert_eq!(reader.rows, 3);
        assert_eq!(headers.len(), 3);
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
        let paths = roots(
            root.as_os_str().as_encoded_bytes(),
            vec![root.clone().into()],
        )
        .unwrap();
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
