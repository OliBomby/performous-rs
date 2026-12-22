//! A single background pass per library reload. Playback never owns or waits
//! for the tagger. A reader keeps the gain it found when it opened the file.
use super::DecoderStop;
use crate::library::{Live, Progress, Song, native_path};
use crate::logging::{
    record_message,
    types::{Level, System},
};
use crate::playlist::Queue;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

mod tags;

// SAFETY: this takes no pointers and changes scheduling only for the caller.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn performous_background_thread();
}

struct Pass {
    roots: Vec<PathBuf>,
    songs: Arc<Vec<Live>>,
    stop: Arc<DecoderStop>,
}

pub(crate) struct Tagger {
    worker: Option<JoinHandle<()>>,
    sender: Option<mpsc::Sender<Pass>>,
    selected: Arc<Mutex<Song>>,
    stop: Option<Arc<DecoderStop>>,
}

fn warn(message: String) {
    record_message(System::SONGS, Level::Warning, message);
}

impl Tagger {
    pub fn start(queue: Arc<Queue>) -> Option<Self> {
        let (sender, receiver) = mpsc::channel::<Pass>();
        let selected = Arc::new(Mutex::new(Song::default()));
        let view = Arc::clone(&selected);
        let worker = thread::Builder::new()
            .name("ReplayGain".into())
            .spawn(move || {
                performous_background_thread();
                for pass in receiver {
                    if let Err(message) = crate::cli::catch_task(|| pass.run(&queue, &view)) {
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
        })
    }

    pub fn update(&mut self, progress: &Progress, selected: Song, reloaded: bool) {
        let enabled = crate::settings::normalize_songs() && progress.done();
        if (!enabled || reloaded)
            && let Some(stop) = self.stop.take()
        {
            stop.request();
        }
        if !enabled {
            return;
        }
        // Never block a frame on a descheduled background thread.
        if let Ok(mut current) = self.selected.try_lock()
            && !current.same(&selected)
        {
            *current = selected;
        }
        if self.stop.is_none()
            && let Some(sender) = &self.sender
        {
            let stop = Arc::new(DecoderStop::default());
            let _ = sender.send(Pass {
                roots: progress.song_roots().clone(),
                songs: progress.songs().snapshot(),
                stop: Arc::clone(&stop),
            });
            self.stop = Some(stop);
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
    fn run(&self, queue: &Queue, view: &Mutex<Song>) {
        self.for_each(queue, view, |paths| {
            if let Err(error) = crate::cli::catch_task(|| tags::process(paths, &self.stop)) {
                warn(format!(
                    "ReplayGain failed for {}: {error}",
                    paths[0].display()
                ));
            }
        });
    }

    fn for_each(&self, queue: &Queue, view: &Mutex<Song>, mut process: impl FnMut(&[PathBuf])) {
        let mut tried = HashSet::new();
        let mut visited = HashSet::new();
        let mut library = self.songs.iter();
        // Include audio without a recognized chart, after handling grouped stems.
        let mut remaining = self.roots.iter().flat_map(walkdir::WalkDir::new);
        while !self.stop.stopped() && crate::settings::normalize_songs() {
            let selected = view.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let queued = queue.snapshot();
            let next = queued
                .items()
                .iter()
                .map(|row| &row.song)
                .chain(std::iter::once(&selected))
                .chain(library.by_ref().map(|row| &row.song))
                .find(|song| !song.is_null() && tried.insert(song.identity()));
            let files = if let Some(song) = next {
                let Some(chart) = song.read() else { continue };
                chart
                    .music
                    .stems
                    .iter()
                    .filter(|stem| !stem.file.is_empty())
                    .filter_map(|stem| native_path(&stem.file).ok().map(PathBuf::from))
                    .collect::<Vec<_>>()
            } else {
                match remaining.next() {
                    None => break,
                    Some(Err(error)) => {
                        warn(format!("ReplayGain directory scan: {error}"));
                        continue;
                    }
                    Some(Ok(entry))
                        if entry.file_type().is_file() && tags::is_audio(entry.path()) =>
                    {
                        vec![entry.into_path()]
                    }
                    _ => continue,
                }
            };
            drop(queued);
            // Charts can contain absolute paths or links outside song folders.
            let paths = files
                .into_iter()
                .filter_map(|path| dunce::canonicalize(path).ok())
                .filter(|path| self.roots.iter().any(|root| path.starts_with(root)))
                .filter(|path| visited.insert(path.clone()))
                .collect::<Vec<_>>();
            if !paths.is_empty() {
                process(&paths);
            }
        }
    }
}

#[cfg(test)]
mod tests;
