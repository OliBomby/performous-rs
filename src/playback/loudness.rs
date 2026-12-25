//! Background loudness measurement, with optional ReplayGain tag export.
//! A reader keeps the gain it found when it opened the file.
use super::{DecoderStop, alternates, reader};
use crate::library::{self, Live, Progress, Song, types::Music};
use crate::logging::{
    record_message,
    types::{Level, System},
};
use crate::playlist::Queue;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

mod cache;
pub(super) use cache::gain;
mod tags;

// SAFETY: this takes no pointers and changes scheduling only for the caller.
#[allow(unsafe_code)]
unsafe extern "C" {
    pub(super) safe fn performous_background_thread();
}

struct Pass {
    roots: Vec<PathBuf>,
    songs: Arc<Vec<Live>>,
    stop: Arc<DecoderStop>,
}

pub(crate) struct Tagger {
    worker: Option<JoinHandle<()>>,
    sender: Option<mpsc::Sender<Pass>>,
    selected: Arc<Mutex<Option<Song>>>,
    stop: Option<Arc<DecoderStop>>,
    writing: bool,
}

fn active(stop: &DecoderStop) -> bool {
    !stop.stopped() && crate::settings::normalize_songs()
}

/// Keep both mixes on the same volume scale. The alternate reader takes
/// its gain on open, which can be long before the next library scan.
pub(super) fn off_vocal_tags(
    backing: &Path,
    stop: &DecoderStop,
) -> Result<Vec<(&'static str, String)>, Box<dyn std::error::Error>> {
    let filename = backing.as_os_str().as_encoded_bytes();
    let (mut comments, tagged) = reader::inspect_audio(filename, stop, |codec| {
        let tags = codec.gain_tags()?;
        let mut comments = Vec::new();
        for (name, value) in [
            ("REPLAYGAIN_TRACK_GAIN", tags.track_gain),
            ("REPLAYGAIN_TRACK_PEAK", tags.track_peak),
            ("R128_TRACK_GAIN", tags.r128),
            (
                "REPLAYGAIN_ALBUM_GAIN",
                codec.metadata(c"REPLAYGAIN_ALBUM_GAIN")?,
            ),
            (
                "REPLAYGAIN_ALBUM_PEAK",
                codec.metadata(c"REPLAYGAIN_ALBUM_PEAK")?,
            ),
            ("R128_ALBUM_GAIN", codec.metadata(c"R128_ALBUM_GAIN")?),
        ] {
            if let Ok(value) = std::str::from_utf8(value)
                && !value.is_empty()
            {
                comments.push((name, value.to_owned()));
            }
        }
        // Some demuxers expose ReplayGain only as AVReplayGain side data.
        let (db, peak) = super::decoder::replay_values(tags.replay);
        if tags.track_gain.is_empty()
            && let Some(db) = db
        {
            comments.push(("REPLAYGAIN_TRACK_GAIN", format!("{db:+.5} dB")));
        }
        if tags.track_peak.is_empty() && peak > 0. {
            comments.push(("REPLAYGAIN_TRACK_PEAK", format!("{peak:.5}")));
        }
        Ok((comments, tags.gain().source != super::GainSource::NoneFound))
    })?;
    if !tagged && active(stop) {
        let (db, peak) = match cache::shared().get(backing) {
            Some(m) => (m.db, m.peak),
            None => reader::measure(std::iter::once(backing), stop)?,
        };
        comments
            .retain(|(key, _)| !matches!(*key, "REPLAYGAIN_TRACK_GAIN" | "REPLAYGAIN_TRACK_PEAK"));
        comments.push(("REPLAYGAIN_TRACK_GAIN", format!("{db:+.2} dB")));
        comments.push(("REPLAYGAIN_TRACK_PEAK", format!("{peak:.8}")));
    }
    Ok(comments)
}

fn warn(message: String) {
    record_message(System::Songs, Level::Warning, message);
}

impl Tagger {
    pub fn start(queue: Arc<Queue>) -> Option<Self> {
        let (sender, receiver) = mpsc::channel::<Pass>();
        let selected = Arc::new(Mutex::new(None));
        let view = Arc::clone(&selected);
        let worker = thread::Builder::new()
            .name("ReplayGain".into())
            .spawn(move || {
                performous_background_thread();
                let cache = cache::shared();
                for pass in receiver {
                    if let Err(message) = crate::cli::catch_task(|| pass.run(&queue, &view, cache))
                    {
                        warn(format!("ReplayGain scan failed: {message}"));
                    }
                }
            })
            .map_err(|error| warn(format!("Cannot start ReplayGain worker: {error}")))
            .ok()?;
        Some(Self {
            worker: Some(worker),
            sender: Some(sender),
            selected,
            stop: None,
            writing: false,
        })
    }

    pub fn update(&mut self, progress: &Progress, selected: Option<Song>, reloaded: bool) {
        let enabled = crate::settings::normalize_songs() && progress.done();
        let writing = crate::settings::write_replaygain_tags();
        if (!enabled || reloaded || self.writing != writing)
            && let Some(stop) = self.stop.take()
        {
            stop.request();
        }
        if !enabled {
            return;
        }
        // Never block a frame on a descheduled background thread.
        if let Ok(mut current) = self.selected.try_lock() {
            *current = selected;
        }
        if let (None, Some(sender)) = (&self.stop, &self.sender) {
            let stop = Arc::new(DecoderStop::default());
            let _ = sender.send(Pass {
                roots: progress.song_roots().clone(),
                songs: progress.songs().snapshot(),
                stop: Arc::clone(&stop),
            });
            self.stop = Some(stop);
            self.writing = writing;
        }
    }
}

impl Drop for Tagger {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.request();
        }
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Pass {
    fn run(&self, queue: &Queue, view: &Mutex<Option<Song>>, cache: &cache::Cache) {
        // Each checkpoint rewrites the whole cache. Double the interval so
        // the total data written grows linearly with a fresh library.
        let mut interval = 32usize;
        let mut pending = 0;
        self.for_each(queue, view, |paths| {
            match crate::cli::catch_task(|| {
                tags::process(
                    paths,
                    &self.stop,
                    cache,
                    crate::settings::write_replaygain_tags,
                )
            }) {
                Ok(true) => {
                    pending += 1;
                    if pending == interval {
                        cache.save();
                        pending = 0;
                        interval = interval.saturating_mul(2);
                    }
                }
                Ok(false) => (),
                Err(error) => {
                    let file = paths[0].display();
                    warn(format!("ReplayGain failed for {file}: {error}"));
                }
            }
        });
        if pending > 0 {
            cache.save();
        }
    }

    // Resolve links before checking folder boundaries and duplicates.
    fn in_library(&self, file: &Path) -> Option<PathBuf> {
        let path = dunce::canonicalize(file).ok()?;
        self.roots
            .iter()
            .any(|root| path.starts_with(root))
            .then_some(path)
    }

    fn loose_files(&self) -> impl Iterator<Item = walkdir::DirEntry> {
        self.roots
            .iter()
            .flat_map(walkdir::WalkDir::new)
            .take_while(|_| active(&self.stop))
            .filter_map(|entry| {
                entry
                    .inspect_err(|e| warn(format!("ReplayGain directory scan: {e}")))
                    .ok()
            })
            .filter(|file| file.file_type().is_file() && alternates::is_audio(file.path()))
    }

    fn for_each(
        &self,
        queue: &Queue,
        view: &Mutex<Option<Song>>,
        mut process: impl FnMut(&[PathBuf]),
    ) {
        let mut tried = HashSet::new();
        let mut visited = HashSet::new();
        let mut durations = HashMap::new();
        let mut visit = |file: &Path| {
            let path = self.in_library(file)?;
            visited.insert(path.clone()).then_some(path)
        };
        let mut library = self.songs.iter();
        let mut loose = self.loose_files();

        while active(&self.stop) {
            // Recheck the queue and selection between groups of stems.
            let selected = view.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let next = queue
                .snapshot()
                .items()
                .iter()
                .map(|row| &row.song)
                .chain(selected.iter())
                .map(|song| (song, true))
                .chain(library.by_ref().map(|row| (&row.song, false)))
                .find(|(song, _)| tried.insert(song.identity()))
                .map(|(song, priority)| (song.clone(), priority));

            let Some((song, priority)) = next else {
                let Some(file) = loose.next() else { break };
                if let Some(path) = visit(file.path()) {
                    process(&[path]);
                }
                continue;
            };

            // Release the chart lock before filesystem access or decoding.
            let music = song.read().music.clone();
            let backing = process_stems(&music, priority, &mut visit, &mut process);

            // Only queued and selected songs need their alternates early.
            // The folder walk picks up all other mixes after chart stems
            // have been grouped. Share probes across requests in one pass.
            if let Some(backing) = backing
                && active(&self.stop)
            {
                let mixes = alternates::find(&music, &backing, &self.stop, |file| {
                    *durations.entry(file.to_owned()).or_insert_with(|| {
                        reader::probe_duration(file.as_os_str().as_encoded_bytes(), &self.stop).ok()
                    })
                });
                for file in mixes {
                    if !active(&self.stop) {
                        return;
                    }
                    if let Some(path) = visit(&file) {
                        process(&[path]);
                    }
                }
            }
        }
    }
}

// Measure stems together when they play together. Priority songs also
// need the full mix path to look up their alternate mixes immediately.
fn process_stems(
    music: &Music,
    priority: bool,
    mut visit: impl FnMut(&Path) -> Option<PathBuf>,
    mut process: impl FnMut(&[PathBuf]),
) -> Option<PathBuf> {
    let mut backing = None;
    let mut stems = Vec::new();
    for stem in music.playable_stems() {
        let Some(path) = library::native_path(&stem.file).ok().and_then(&mut visit) else {
            continue;
        };
        if stem.name == "background" {
            if priority {
                backing = Some(path.clone());
            }
            // A full mix never plays alongside a declared instrumental.
            if music.has_track("Instrumental") {
                process(&[path]);
                continue;
            }
        }
        stems.push(path);
    }
    if !stems.is_empty() {
        process(&stems);
    }
    backing
}

#[cfg(test)]
mod tests;
