//! Only the loading thread owns the cache index. The UI can retain live songs
//! from an earlier scan until it is ready to switch to the new snapshot.
use super::{
    Cached, Event, Progress, Refresh, Song,
    media::Listing,
    native_path,
    scan::Entry,
    types::{Chart, Header, ParseReport, Text},
};
use crate::{
    assets::{LogPaths, types::Name},
    logging::{
        record,
        types::{Level, System},
    },
    profiler::Profile,
};
use rayon::prelude::*;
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

    fn capture_header(&self, headers: &mut Vec<Header>, warn: impl FnOnce(&[u8], std::str::Utf8Error)) {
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

struct Prepared {
    song: Song,
    reused: bool,
}

trait Host: Sync {
    fn display_path(&self, path: &[u8]) -> io::Result<Vec<u8>>;
    fn write_time(&self, path: &Path) -> io::Result<i64>;
    fn prepare_file(&self, path: &Path, cached: Option<&Cached>, listing: &mut Listing) -> io::Result<Option<Song>>;
    fn publish_file(&mut self, song: Song, cached: Option<&mut Cached>, headers: &mut Vec<Header>) -> io::Result<bool>;
    fn export_list(&mut self) -> io::Result<()>;
}

struct DesktopScan<'a> {
    progress: &'a Progress,
    index: &'a crate::catalog::SongIndex,
    export: &'a [u8],
}

impl<'a> DesktopScan<'a> {
    fn new(progress: &'a Progress, index: &'a crate::catalog::SongIndex, export: &'a [u8]) -> Self {
        Self {
            progress,
            index,
            export,
        }
    }

    fn publish(&self, chart: &Song) -> io::Result<()> {
        let id = self.index.link(chart.clone(), &Text).map_err(io::Error::other)?;
        self.progress.songs().publish(id, chart.clone());
        Ok(())
    }

    fn publish_cached(&self, live: Song, row: &mut Cached, headers: &mut Vec<Header>) -> io::Result<()> {
        match row {
            Cached::Stale => unreachable!("a stale file always needs a new header"),
            Cached::Live { chart, .. } => {
                // Preview edits on an earlier visit belong in this copy.
                let _guard = self.progress.lock_browser();
                chart.read().cache_for_scan(headers);
                self.publish(chart)?;
            }
            Cached::Saved { header, .. } => {
                let mtime = header.mtime;
                let update = live.read().cache_update();
                let result = self.publish(&live);
                // A failed link still contributes a cache row. Retain
                // the original so another root can retry the restore.
                let base = if result.is_ok() {
                    std::mem::take(header.as_mut())
                } else {
                    header.as_ref().clone()
                };
                headers.push(update(base));
                result?;
                *row = Cached::Live { chart: live, mtime };
            }
        }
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

    fn prepare_file(&self, path: &Path, cached: Option<&Cached>, listing: &mut Listing) -> io::Result<Option<Song>> {
        if let Some(row) = cached {
            return match row {
                Cached::Saved { header, random_index } => header
                    .restore_chart(*random_index)
                    .map(Song::new)
                    .map(Some)
                    .map_err(io::Error::other),
                Cached::Live { chart, .. } => Ok(Some(chart.clone())),
                Cached::Stale => unreachable!("stale charts are reparsed"),
            };
        }
        let mut chart = fresh_chart(path, fastrand::i32(0..))?;
        let mut report = ParseReport::default();
        if let Err(error) = chart.header_pass(&mut report, listing) {
            if report.platform_error {
                return Err(io::Error::other(error));
            }
            let label = Host::display_path(self, path.as_os_str().as_encoded_bytes())?;
            record(
                System::Songs,
                Level::Warning,
                &parse_warning(&label, report.line, &error),
            );
            return Ok(None);
        }
        Ok(Some(Song::new(chart)))
    }

    fn publish_file(&mut self, song: Song, cached: Option<&mut Cached>, headers: &mut Vec<Header>) -> io::Result<bool> {
        if let Some(row) = cached {
            self.publish_cached(song, row, headers)?;
        } else {
            song.read().cache_for_scan(headers);
            self.publish(&song)?;
        }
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
                &format!("Error setting cover image for song={}(", chart.info.description()),
                &self.display_path(chart.folder_bytes())?,
                &format!("). Exception={}", error.message),
            );
        }
        Ok(())
    }
}

// Directory names in log messages can contain non-UTF-8 bytes.
fn report(system: System, level: Level, prefix: &str, path: &[u8], suffix: &str) {
    record(system, level, &[prefix.as_bytes(), path, suffix.as_bytes()].concat());
}

impl Cached {
    fn reusable(&self, current: i64, listing: &mut Listing) -> bool {
        if current == 0 || current != self.mtime() {
            return false;
        }
        // Repeated roots share a live chart already checked on this scan.
        let Self::Saved { header, .. } = self else {
            return true;
        };
        // Discovery can also change when every cached file still exists.
        if !header.folder.is_empty()
            && listing.inspect(Path::new(&header.folder)).ok() != Some(header.media_fingerprint)
        {
            return false;
        }
        // Reparse if a companion disappeared. Only the original chart
        // distinguishes explicit paths from automatically discovered ones.
        header
            .music
            .iter()
            .chain([&header.midi, &header.cover, &header.background, &header.video])
            .all(|file| file.is_empty() || listing.known_file(Path::new(file)) || Path::new(file).is_file())
    }
}

// A stale entry stays in the index so duplicate roots still compare the
// original timestamp. Only an unchanged chart may reuse a live song.
fn prepare(
    host: &impl Host,
    entry: &Event,
    cached: Option<&Cached>,
    reader: &mut ReaderState,
) -> io::Result<Option<Prepared>> {
    let path = match entry {
        Event::DepthLimit(path) => {
            report(
                System::Songs,
                Level::Info,
                ">>> Not scanning for songs on ",
                &host.display_path(path.as_os_str().as_encoded_bytes())?,
                ", maximum depth reached (possibly due to cyclic symlinks.)",
            );
            return Ok(None);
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
            return Ok(None);
        }
        Event::File(path) => path,
        Event::Continue => return Ok(None),
    };
    let reusable = match cached {
        Some(row) if row.reusable(host.write_time(path)?, &mut reader.listing) => Some(row),
        _ => None,
    };
    // Resolving a display path can open every component on disk. Only do
    // that for individual cache misses when detailed tracing is enabled.
    if reusable.is_none() && crate::logging::tracing() {
        let reason = if cached.is_some() {
            " or its media changed on disk."
        } else {
            " is new."
        };
        report(
            System::Songs,
            Level::Trace,
            "Song=",
            &host.display_path(path.as_os_str().as_encoded_bytes())?,
            reason,
        );
    }
    let Some(song) = host.prepare_file(path, reusable, &mut reader.listing)? else {
        return Ok(None);
    };
    // Path resolution can touch disk. A transient failure can be retried by search.
    let _ = song.read().search_folder(&mut reader.paths);
    Ok(Some(Prepared {
        song,
        reused: reusable.is_some(),
    }))
}

fn publish(
    host: &mut impl Host,
    prepared: Option<Prepared>,
    cached: Option<&mut Cached>,
    headers: &mut Vec<Header>,
) -> io::Result<bool> {
    let Some(Prepared { song, reused }) = prepared else {
        return Ok(false);
    };
    host.publish_file(song, cached.filter(|_| reused), headers)
}

impl Refresh {
    fn commit(&mut self, host: &mut impl Host, entry: &Event, prepared: io::Result<Option<Prepared>>) -> bool {
        let reused = matches!(&prepared, Ok(Some(song)) if song.reused);
        let (cached, rows) = self.entry(entry);
        let position = rows.len();
        // Only a unique saved row can be unchanged. Repeated roots may
        // carry live preview edits from the browser.
        let before = match cached.as_deref() {
            Some(Cached::Saved { header, .. }) if reused => Some(header.derived_fields()),
            _ => None,
        };
        let result = prepared.and_then(|song| publish(host, song, cached, rows));
        // Unrelated text files add no row. Missing old rows are detected by
        // the final count or a change in the position of the next header.
        if let Some(row) = rows.get(position) {
            self.dirty |= before != Some(row.derived_fields());
        }
        result.unwrap_or_else(|error| {
            record(
                System::Songs,
                Level::Warning,
                format!("Skipping {entry:?}: {error}").as_bytes(),
            );
            false
        })
    }
}

struct ReaderState {
    paths: LogPaths,
    listing: Listing,
}

impl Default for ReaderState {
    fn default() -> Self {
        Self {
            paths: LogPaths::new(&crate::assets::locations().base),
            listing: Listing::default(),
        }
    }
}

type Events = smallvec::SmallVec<[Event; 1]>;
type PreparedEvent = (Event, io::Result<Option<Prepared>>);

enum Work {
    Descend(std::path::PathBuf),
    Ready(smallvec::SmallVec<[PreparedEvent; 1]>),
}

fn scan_warning(folder: &Path, error: io::Error) {
    record(
        System::Songs,
        Level::Warning,
        format!("Skipping entry under {}: {error}", folder.display()).as_bytes(),
    );
}

impl ReaderState {
    fn read(&mut self, task: Entry, depth: usize, progress: &Progress, index: &Refresh, host: &impl Host) -> Work {
        if !progress.running() {
            return Work::Ready(Default::default());
        }
        let events = match task {
            Entry::Event(event) => smallvec::smallvec![event],
            Entry::Folder(folder) => match self.leaf(&folder, depth) {
                Ok(Some(events)) => events,
                Ok(None) => return Work::Descend(folder),
                Err(error) => {
                    scan_warning(&folder, error);
                    return Work::Ready(Default::default());
                }
            },
        };
        Work::Ready(
            events
                .into_iter()
                .take_while(|_| progress.running())
                .map(|event| {
                    let row = match &event {
                        Event::File(path) => index.lookup(path.as_os_str().as_encoded_bytes()),
                        _ => None,
                    };
                    let result = prepare(host, &event, row, self);
                    (event, result)
                })
                .collect(),
        )
    }

    // Most libraries contain one small folder per song. Read it once for
    // both chart detection and media discovery. Leave larger directories
    // and branches to the streaming walk so read-ahead stays bounded.
    fn leaf(&mut self, folder: &Path, depth: usize) -> io::Result<Option<Events>> {
        let mut files = smallvec::SmallVec::<[std::fs::DirEntry; 8]>::new();
        let mut events = Events::new();
        for item in std::fs::read_dir(folder)? {
            let Ok(item) = item else { return Ok(None) };
            if files.len() == 32 || events.len() == 4 {
                return Ok(None);
            }
            match super::scan::classify(&item, depth) {
                Ok(Some(Entry::Event(event))) => events.push(event),
                Ok(None) => {}
                _ => return Ok(None),
            }
            files.push(item);
        }
        if !events.is_empty() {
            self.listing.collect(folder, files.into_iter().map(Ok))?;
        }
        Ok(Some(events))
    }
}

pub(super) fn run_scan(
    request: &mut super::Reload,
    index: &crate::catalog::SongIndex,
    export: &[u8],
    initialize: Option<impl FnOnce(&crate::catalog::SongIndex) + Send>,
) {
    // Bound disk concurrency and leave CPU time for the menu and audio.
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .saturating_sub(2)
        .clamp(1, 6);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("Song reader {i}"))
        .build();
    let scan = || {
        request.scan(index, export, || {
            if let Some(init) = initialize {
                init(index);
            }
        })
    };
    let result = match pool {
        Ok(pool) => pool.install(scan),
        Err(_) => scan(),
    };
    if let Err(error) = result {
        record(
            System::Songs,
            Level::Error,
            format!("Song loader error: {error}").as_bytes(),
        );
    }
}

impl super::Reload {
    fn scan(
        &mut self,
        index: &crate::catalog::SongIndex,
        export: &[u8],
        initialize: impl FnOnce() + Send,
    ) -> io::Result<()> {
        self.state.songs().clear();
        self.state.song_roots().clear();
        let folders = match self.resolve_folders() {
            Ok(folders) => folders,
            Err(error) => {
                // A failed folder lookup cannot leave score consumers waiting.
                initialize();
                return Err(error);
            }
        };
        let state = &self.state;
        *state.song_roots() = folders
            .iter()
            .filter_map(|root| dunce::canonicalize(native_path(&root.bytes).ok()?).ok())
            .collect();
        let cache = crate::assets::locations().cache.join("songs-v2.jsonl");
        let mut visitor = DesktopScan::new(state, index, export);
        state.load(&cache, &folders, &mut visitor, initialize, || fastrand::i32(0..))
    }

    fn resolve_folders(&mut self) -> io::Result<Vec<Name>> {
        // Windows configuration strings use the native narrow encoding.
        // Convert them only on the worker, before expanding DATADIR and ~.
        #[cfg(windows)]
        for folder in &mut self.folders {
            if let std::borrow::Cow::Owned(bytes) = crate::assets::path_bytes(&folder.bytes)? {
                folder.bytes = bytes;
            }
        }
        crate::assets::installation()?.song_folders(&self.folders, &[])
    }
}

impl Progress {
    fn load(
        &self,
        cache: &Path,
        folders: &[Name],
        host: &mut impl Host,
        initialize: impl FnOnce() + Send,
        random: impl FnMut() -> i32 + Send,
    ) -> io::Result<()> {
        let start = Instant::now();
        let mut profile = Profile::default();
        record(System::SongCache, Level::Notice, b"Reading song cache file...");
        let read = || -> io::Result<_> {
            let (rows, skipped) = super::cache::read_rows(cache, || self.running())?;
            let index = self.index_rows(rows.into_iter(), random);
            Ok((index, skipped))
        };
        // Both files are independent. Wait for persistent IDs before
        // publishing even the first song. Keep the serial fallback local.
        let rows = if rayon::current_thread_index().is_some() {
            rayon::join(initialize, read).1
        } else {
            initialize();
            read()
        };
        if !self.running() {
            return Ok(());
        }
        let cache_name = || host.display_path(cache.as_os_str().as_encoded_bytes());
        let mut index = match rows {
            Ok((mut index, skipped)) => {
                if skipped != 0 {
                    index.dirty = true;
                    report(
                        System::SongCache,
                        Level::Warning,
                        &format!("Ignoring {skipped} invalid entries in "),
                        &cache_name()?,
                        "",
                    );
                }
                index
            }
            Err(error) => {
                report(
                    System::SongCache,
                    Level::Warning,
                    "Cannot read ",
                    &cache_name()?,
                    &format!(". Rebuilding cache: {error}"),
                );
                super::refresh(0)
            }
        };
        profile.checkpoint("load-cache", start.elapsed().as_nanos() as i64);
        record(
            System::SongCache,
            Level::Notice,
            b"Finished reading the song cache. Will now check songs on disk to update it if necessary.",
        );

        let mut total = 0usize;
        for folder in folders {
            if !self.running() {
                break;
            }
            total += self.scan_folder(folder, &mut index, host)?;
        }
        profile.checkpoint("build-list", start.elapsed().as_nanos() as i64);

        let result = self.finish_scan(cache, &mut index, host, total);
        crate::logging::record_message(System::Profiler, Level::Debug, profile.report("songloader"));
        result
    }

    fn scan_folder(&self, folder: &Name, index: &mut Refresh, host: &mut impl Host) -> io::Result<usize> {
        const NEXT_LINE: &str = "\n             └---";
        let name = host.display_path(&folder.bytes)?;
        let root = native_path(&folder.bytes)?;
        match root.metadata() {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if !matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                report(
                    System::Songs,
                    Level::Error,
                    "Scanning directory=",
                    &name,
                    &format!(".{NEXT_LINE}Error scanning folder. Exception={error}"),
                );
                return Ok(0);
            }
            _ => {
                report(
                    System::Songs,
                    Level::Info,
                    "Not scanning directory=",
                    &name,
                    " (no such directory).",
                );
                return Ok(0);
            }
        }

        let count = self.scan_entries(root, index, host).unwrap_or_else(|error| {
            report(
                System::Songs,
                Level::Error,
                "Error accessing ",
                &name,
                &format!(". Exception={error}"),
            );
            0
        });
        if count > 0 && self.running() {
            report(
                System::Songs,
                Level::Info,
                "Scanning directory=",
                &name,
                &format!(".{NEXT_LINE}Loaded {count} songs."),
            );
        }
        Ok(count)
    }

    fn scan_entries(&self, root: &Path, index: &mut Refresh, host: &mut impl Host) -> io::Result<usize> {
        let parallelism = rayon::current_thread_index().map_or(1, |_| rayon::current_num_threads());
        let mut readers: Vec<_> = (0..parallelism).map(|_| ReaderState::default()).collect();
        self.scan_directory(root, 1, index, host, &mut readers)
    }

    fn scan_directory(
        &self,
        root: &Path,
        depth: usize,
        index: &mut Refresh,
        host: &mut impl Host,
        readers: &mut [ReaderState],
    ) -> io::Result<usize> {
        let mut entries = std::fs::read_dir(root)?
            .take_while(|_| self.running())
            .filter_map(
                |entry| match entry.and_then(|item| super::scan::classify(&item, depth)) {
                    Ok(task) => task,
                    Err(error) => {
                        scan_warning(root, error);
                        None
                    }
                },
            );
        let mut count = 0;
        while self.running() {
            // Publish the first song without waiting for a full batch.
            let size = if self.songs().count() == 0 || readers.len() == 1 {
                1
            } else {
                1024
            };
            let batch: Vec<_> = entries.by_ref().take(size).collect();
            if batch.is_empty() {
                break;
            }
            let read = |reader: &mut ReaderState, task| reader.read(task, depth + 1, self, index, host);
            let results: Vec<_> = if batch.len() > 1 {
                let size = batch.len().div_ceil(readers.len());
                batch
                    .into_par_iter()
                    .chunks(size)
                    .zip(readers.par_iter_mut())
                    .flat_map_iter(|(chunk, reader)| chunk.into_iter().map(|task| read(reader, task)))
                    .collect()
            } else {
                vec![read(&mut readers[0], batch.into_iter().next().unwrap())]
            };
            // Commit in native depth-first order, including repeated roots.
            for work in results {
                if !self.running() {
                    return Ok(count);
                }
                match work {
                    Work::Descend(folder) => match self.scan_directory(&folder, depth + 1, index, host, readers) {
                        Ok(loaded) => count += loaded,
                        Err(error) => scan_warning(&folder, error),
                    },
                    Work::Ready(songs) => {
                        for (entry, prepared) in songs {
                            if !self.running() {
                                return Ok(count);
                            }
                            count += usize::from(index.commit(host, &entry, prepared));
                        }
                    }
                }
            }
        }
        Ok(count)
    }

    fn finish_scan(&self, cache: &Path, index: &mut Refresh, host: &mut impl Host, total: usize) -> io::Result<()> {
        // A cancelled scan cannot replace the previous complete cache.
        if !self.running() {
            return Ok(());
        }
        host.export_list()?;
        record(
            System::Songs,
            Level::Notice,
            format!("Done. Loaded {total} songs.").as_bytes(),
        );
        if index.needs_save() {
            index.save(cache, self)?;
        }
        if self.running() {
            record(System::Songs, Level::Notice, b"Done updating cache.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        assets::roots,
        library::{progress, read_cache, types::LoadPass},
    };
    use std::{fs, path::PathBuf};

    fn visit(
        host: &mut impl Host,
        entry: &Event,
        cached: Option<&mut Cached>,
        headers: &mut Vec<Header>,
    ) -> io::Result<bool> {
        let prepared = prepare(host, entry, cached.as_deref(), &mut ReaderState::default())?;
        publish(host, prepared, cached, headers)
    }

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

        fn prepare_file(&self, path: &Path, _: Option<&Cached>, _: &mut Listing) -> io::Result<Option<Song>> {
            Ok(Some(Song::new(fresh_chart(path, 1)?)))
        }

        fn publish_file(
            &mut self,
            song: Song,
            cached: Option<&mut Cached>,
            headers: &mut Vec<Header>,
        ) -> io::Result<bool> {
            self.rows += 1;
            if self.stop {
                assert!(matches!(cached, Some(Cached::Saved { random_index: 7, .. })));
                self.state.cancel();
            } else {
                assert!(cached.is_none());
            }
            headers.push(Header {
                filename: song.read().filename.to_str().unwrap().into(),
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
        let next = chart.cache_update()(saved);
        assert_eq!(
            serde_json::to_vec(&next).unwrap(),
            serde_json::to_vec(&reference).unwrap()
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
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("song.txt");
        fs::write(
            &path,
            "#TITLE:Song\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n",
        )
        .unwrap();
        fs::write(root.join("song.ogg"), "").unwrap();
        let mut chart = fresh_chart(&path, 1).unwrap();
        chart
            .update_chart(LoadPass::Header, &mut ParseReport::default())
            .unwrap();
        let mut headers = Vec::new();
        chart.cache_for_scan(&mut headers);
        let file = root.join("songs.json");
        crate::library::save_cache(&file, headers).unwrap();
        let mut refresh = crate::library::refresh(1);
        refresh.remember(read_cache(file).unwrap().songs.pop().unwrap(), 7);
        let cached = refresh.lookup(chart.filename_bytes()).unwrap();
        let expected = crate::library::file_clock::write_time(&path).unwrap();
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
            let state = progress();
            let index = crate::catalog::SongIndex::default();
            let mut host = DesktopScan::new(&state, &index, &[]);
            fs::write(
                &file,
                "#TITLE:Song\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n",
            )
            .unwrap();
            fs::write(link.join("song.ogg"), "").unwrap();
            visit(&mut host, &Event::File(file.clone()), None, &mut Vec::new()).unwrap();
            state.songs().snapshot()[0].song.clone()
        };
        let original = scan();
        fs::remove_file(&link).unwrap();
        symlink(&second, &link).unwrap();
        let mut paths = crate::assets::LogPaths::new(&crate::assets::locations().base);
        assert_eq!(
            original.read().search_folder(&mut paths).unwrap(),
            paths.label(first.as_os_str().as_encoded_bytes()).unwrap().as_ref()
        );
        assert_eq!(
            scan().read().search_folder(&mut paths).unwrap(),
            paths.label(second.as_os_str().as_encoded_bytes()).unwrap().as_ref()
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
        state.load(&cache, &roots, &mut host, || {}, || 1).unwrap();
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
            .update_chart(LoadPass::Header, &mut ParseReport::default())
            .unwrap();
        let cache = dir.path().join("songs.json");
        crate::library::save_cache(&cache, vec![chart.cache_header().unwrap()]).unwrap();
        let mut row = Cached::Saved {
            header: Box::new(read_cache(cache).unwrap().songs.pop().unwrap()),
            random_index: 7,
        };
        assert!(row.reusable(chart.mtime, &mut Listing::default()));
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
            .update_chart(LoadPass::Header, &mut ParseReport::default())
            .unwrap();
        assert_eq!(chart.music.backing_audio(), original.as_os_str().as_encoded_bytes());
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
        assert_eq!(state.songs().snapshot()[0].song.read().music.backing_audio(), expected);
        assert_eq!(saved[0].restore(2).music.backing_audio(), expected);
    }

    #[test]
    fn unchanged_scan_leaves_cache_in_place_and_repairs_invalid_or_removed_rows() {
        crate::settings::install_catalog_test_settings();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let cache = root.join("songs.jsonl");
        let index = crate::catalog::SongIndex::default();
        let scan = || {
            let state = progress();
            assert!(state.start());
            let mut host = DesktopScan::new(&state, &index, &[]);
            state
                .load(&cache, &[root.to_owned().into()], &mut host, || {}, || 1)
                .unwrap();
            read_cache(&cache).unwrap()
        };
        for name in ["one", "two"] {
            let folder = root.join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("song.ogg"), "").unwrap();
            fs::write(
                folder.join("song.txt"),
                format!("#TITLE:{name}\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n"),
            )
            .unwrap();
        }
        assert_eq!(scan().songs.len(), 2);
        let original = root.join("original");
        fs::hard_link(&cache, &original).unwrap();
        fs::write(root.join("readme.txt"), "These are not lyrics.").unwrap();
        assert_eq!(scan().songs.len(), 2);
        assert!(same_file::is_same_file(&original, &cache).unwrap());
        use std::io::Write;
        writeln!(fs::OpenOptions::new().append(true).open(&cache).unwrap(), "bad").unwrap();
        let repaired = scan();
        assert_eq!(repaired.skipped, 0);
        let mut rows = repaired.songs;
        let first = rows[0].filename.clone();
        rows.reverse();
        rows[0].duration = 123.;
        rows[1].status = 2;
        crate::library::save_cache(&cache, rows).unwrap();
        let normalized = scan().songs;
        assert_eq!(normalized[0].filename, first);
        assert!(normalized.iter().all(|row| row.duration == 0. && row.status == 1));
        fs::write(root.join("one/cover.jpg"), "").unwrap();
        assert_eq!(scan().songs.iter().filter(|row| !row.cover.is_empty()).count(), 1);
        fs::remove_file(root.join("one/song.txt")).unwrap();
        assert_eq!(scan().songs.len(), 1);
    }

    #[test]
    fn parallel_scan_preserves_order_ids_and_cached_identity_across_roots() {
        crate::settings::install_catalog_test_settings();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("songs");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("song.ogg"), "").unwrap();
        for i in 0..300 {
            // Mix shared folders, small leaves and nested branches in the
            // same batch. The streaming walk defines the expected order.
            let parent = match i % 3 {
                0 => folder.clone(),
                1 => folder.join(format!("album-{i}")),
                _ => folder.join("nested").join(format!("album-{i}")),
            };
            if parent != folder {
                fs::create_dir_all(&parent).unwrap();
                fs::write(parent.join("song.ogg"), "").unwrap();
            }
            fs::write(
                parent.join(format!("{i}.txt")),
                format!("#TITLE:Track {i}\n#ARTIST:Band\n#BPM:120\n#MP3:song.ogg\n: 0 2 9 a\nE\n"),
            )
            .unwrap();
        }
        let expected: Vec<_> = super::super::scan(&folder)
            .unwrap()
            .filter_map(|entry| match entry.unwrap() {
                Event::File(path) => Some(path),
                _ => None,
            })
            .collect();
        let index = crate::catalog::SongIndex::default();
        let cache = dir.path().join("songs.jsonl");
        let pool = rayon::ThreadPoolBuilder::new().num_threads(3).build().unwrap();
        for copies in 1..=2 {
            let state = progress();
            assert!(state.start());
            let folders = vec![Name::from(folder.clone()); copies];
            let mut host = DesktopScan::new(&state, &index, &[]);
            pool.install(|| state.load(&cache, &folders, &mut host, || {}, || 1))
                .unwrap();
            let rows = state.songs().snapshot();
            assert_eq!(rows.len(), 300 * copies);
            let headers = read_cache(&cache).unwrap().songs;
            assert_eq!(headers.len(), rows.len());
            for (i, row) in rows.iter().enumerate() {
                let position = i % 300;
                assert_eq!(row.id, position as u32);
                assert_eq!(row.song.read().filename, expected[position]);
                assert_eq!(Path::new(&headers[i].filename), expected[position]);
                assert_eq!(row.song, rows[position].song);
            }
        }
    }

    #[test]
    fn rebuilds_corrupt_cache_then_preserves_it_on_cancelled_rescan() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("song.txt"), "").unwrap();
        let cache = root.join("songs.json");
        fs::write(&cache, "[invalid").unwrap();
        let paths = roots(root, [root.to_path_buf().into()]).unwrap();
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
            state.load(&cache, &folders, &mut reader, || {}, || 7).unwrap();
            state.finish();
            assert_eq!(reader.rows, if stop { 1 } else { 2 });
            assert_eq!(reader.exported, !stop);
            assert_eq!(state.take_notice(), !stop);
            assert_eq!(read_cache(&cache).unwrap().songs.len(), 2);
        }
    }
}
