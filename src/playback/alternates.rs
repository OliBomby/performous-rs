//! Full mixes beside the backing file are alternatives, never additional stems.
use super::{AudioReader, DecoderStop, Stream, reader, stems};
use crate::library::{self, types::Music};
use lofty::file::FileType;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

pub(super) fn is_audio(path: &Path) -> bool {
    match FileType::from_path(path) {
        Some(FileType::Mp4) => path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("m4a") || s.eq_ignore_ascii_case("m4b")),
        Some(_) => true,
        None => false,
    }
}

pub(super) fn matches_duration(reference: f64, duration: f64) -> bool {
    const TOLERANCE_SECONDS: f64 = 2.;
    reference > 0. && duration > 0. && (duration - reference).abs() <= TOLERANCE_SECONDS
}

/// Only inspect direct, regular siblings. Resolve the chart's paths first so
/// relative components and links cannot put an existing stem back in the list.
pub(super) fn find(
    files: &Music,
    backing: &Path,
    stop: &DecoderStop,
    mut probe: impl FnMut(&Path) -> Option<f64>,
) -> Vec<PathBuf> {
    let Some(folder) = backing.parent() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut candidates: Vec<_> = entries
        .flatten()
        .take_while(|_| !stop.stopped())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|file| file != backing && is_audio(file) && !Music::reserved_stem(file))
        .collect();
    for stem in &files.stems {
        if candidates.is_empty() || stop.stopped() {
            return Vec::new();
        }
        if stem.name != "background"
            && !stem.file.is_empty()
            && let Ok(path) = library::native_path(&stem.file).and_then(dunce::canonicalize)
        {
            candidates.retain(|file| file != &path);
        }
    }
    if candidates.is_empty() || stop.stopped() {
        return Vec::new();
    }
    let Some(duration) = probe(backing) else {
        return Vec::new();
    };
    if !duration.is_finite() || duration <= 0. {
        return Vec::new();
    }
    candidates.sort_unstable();
    candidates.retain(|file| {
        !stop.stopped() && probe(file).is_some_and(|other| matches_duration(duration, other))
    });
    candidates
}

/// The mixer owns only a handle to the active PCM stream. Retiring a reader
/// can join a decoder, so that always happens on the loader or on teardown.
pub(super) enum Mix {
    Chart,
    Instrumental(usize),
    File(Stream),
}

enum Source {
    Chart,
    Instrumental(usize),
    File(Option<AudioReader>),
}

struct Choice {
    path: PathBuf,
    source: Source,
}

fn discover(
    files: &Music,
    duration: f64,
    instrumental: Option<(usize, f64)>,
    stop: &DecoderStop,
) -> std::io::Result<Vec<Choice>> {
    let backing = dunce::canonicalize(library::native_path(files.backing_audio())?)?;
    let mut choices = vec![Choice {
        path: backing.clone(),
        source: Source::Chart,
    }];
    // Reuse the chart reader without changing its vocal mute setting.
    if let Some((index, length)) = instrumental
        && matches_duration(duration, length)
        && let Ok(path) =
            library::native_path(files.track("Instrumental")).and_then(dunce::canonicalize)
        && path != backing
        && path.parent() == backing.parent()
    {
        choices.push(Choice {
            path,
            source: Source::Instrumental(index),
        });
    }
    choices.extend(
        find(files, &backing, stop, |file| {
            if file == backing {
                Some(duration)
            } else {
                reader::probe_duration(file.as_os_str().as_encoded_bytes(), stop).ok()
            }
        })
        .into_iter()
        .map(|path| Choice {
            path,
            source: Source::File(None),
        }),
    );
    Ok(choices)
}

#[derive(Default)]
struct State {
    choices: Vec<Choice>,
    generated: Option<PathBuf>,
    requested: usize,
    playing: usize,
}

impl State {
    fn add_file(&mut self, path: PathBuf) {
        if self.choices.is_empty() {
            self.generated = Some(path);
        } else if !self.choices.iter().any(|choice| choice.path == path) {
            self.choices.push(Choice {
                path,
                source: Source::File(None),
            });
        }
    }

    // When the user presses Ctrl+B faster than we can open files, skip
    // directly to the requested choice. Otherwise keep just one mix warm.
    fn target(&self) -> usize {
        if self.requested == self.playing {
            (self.playing + 1) % self.choices.len()
        } else {
            self.requested
        }
    }

    fn remove_failed(&mut self, index: usize) {
        self.choices.remove(index);
        if self.playing > index {
            self.playing -= 1;
        }
        if self.requested > index {
            self.requested -= 1;
        } else if self.requested == index {
            self.requested %= self.choices.len();
        }
    }
}

#[derive(Default)]
struct Pending {
    state: Mutex<State>,
    stop: DecoderStop,
}

impl Pending {
    fn load(&self, choices: Vec<Choice>, rate: u32) {
        if choices.is_empty() || self.stop.stopped() {
            return;
        }
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.requested %= choices.len();
            state.choices = choices;
            if let Some(path) = state.generated.take() {
                state.add_file(path);
            }
        }
        while !self.stop.stopped() {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let target = state.target();
            let playing = state.playing;
            // Do not open a third reader even transiently. Release the lock
            // before joining, opening a file or waiting for the next switch.
            if let Some(old) = state
                .choices
                .iter_mut()
                .enumerate()
                .find_map(|(i, choice)| {
                    if i != target
                        && i != playing
                        && let Source::File(reader) = &mut choice.source
                    {
                        return reader.take();
                    }
                    None
                })
            {
                drop(state);
                drop(old);
                continue;
            }
            if !matches!(state.choices[target].source, Source::File(None)) {
                drop(state);
                if !self.stop.stopped() {
                    thread::park();
                }
                continue;
            }
            let file = state.choices[target].path.clone();
            drop(state);
            let result = stems::open_audio(file.as_os_str().as_encoded_bytes(), rate);
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            match result {
                Ok(reader) => state.choices[target].source = Source::File(Some(reader)),
                Err(_) => state.remove_failed(target),
            }
        }
    }
}

pub(super) struct Alternates {
    backing: Vec<u8>,
    pending: Arc<Pending>,
    worker: Option<JoinHandle<()>>,
}

impl Alternates {
    pub(super) fn start(
        files: Music,
        rate: u32,
        duration: f64,
        instrumental: Option<(usize, f64)>,
    ) -> Option<Self> {
        if !duration.is_finite() || duration <= 0. {
            return None;
        }
        let backing = files.backing_audio().to_vec();
        let pending = Arc::new(Pending::default());
        let job = Arc::clone(&pending);
        let worker = thread::Builder::new()
            .name("alternate mixes".into())
            .spawn(move || {
                if let Ok(choices) = discover(&files, duration, instrumental, &job.stop) {
                    job.load(choices, rate);
                }
            })
            .ok()?;
        Some(Self {
            backing,
            pending,
            worker: Some(worker),
        })
    }

    pub(super) fn generated(&self, backing: &[u8], path: PathBuf) -> bool {
        if backing != self.backing {
            return false;
        }
        self.pending
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .add_file(path);
        self.wake();
        true
    }

    fn wake(&self) {
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    #[cfg(test)]
    pub(super) fn discovered(&self) -> bool {
        !self.pending.state.lock().unwrap().choices.is_empty()
    }

    pub(super) fn cycle(&self) -> Option<String> {
        let mut state = self.pending.state.lock().unwrap_or_else(|e| e.into_inner());
        // Keep early presses during discovery without waiting on filesystem I/O.
        if state.choices.len() == 1 {
            return None;
        }
        state.requested = state.requested.wrapping_add(1);
        if state.choices.len() < 2 {
            return None;
        }
        state.requested %= state.choices.len();
        let name = state.choices[state.requested]
            .path
            .file_name()?
            .to_string_lossy()
            .into_owned();
        drop(state);
        self.wake();
        Some(name)
    }

    // Audio callback: hold the current mix until the requested reader has
    // buffered PCM for this block, including after a seek or a song reload.
    pub(super) fn update(&self, mix: &mut Mix, position: i64, count: usize) {
        let Ok(mut state) = self.pending.state.try_lock() else {
            return;
        };
        if state.choices.len() < 2 {
            return;
        }
        let target = state.target();
        let next = match &state.choices[target].source {
            Source::File(Some(reader)) => {
                let stream = reader.samples();
                if !prepare(stream, position, count) || target != state.requested {
                    return;
                }
                Mix::File(stream.clone())
            }
            Source::File(None) => return,
            _ if target != state.requested => return,
            Source::Chart => Mix::Chart,
            Source::Instrumental(index) => Mix::Instrumental(*index),
        };
        *mix = next;
        state.playing = target;
        drop(state);
        self.wake();
    }
}

// Keep the spare reader on the same timeline as the chart. Unlike a
// required track at startup, it can always wait for another callback.
fn prepare(stream: &Stream, position: i64, count: usize) -> bool {
    let end = position.saturating_add(count as i64).max(0);
    let position = position.max(0);
    let Ok(mut buffer) = stream.shared.state.try_lock() else {
        return false;
    };
    if buffer.quit {
        return false;
    }
    let size = buffer.data.len() as i64;
    if position < buffer.read || position - buffer.read >= size {
        buffer.seek = true;
        buffer.invalidate();
    }
    let wake = buffer.consume_to(position);
    let buffered = buffer.write - position;
    // Match Stream::read's end-of-track rule, including the last partial
    // block of an alternate a little shorter than the chart.
    let ready = !buffer.seek
        && buffer.eof.is_none_or(|eof| end < eof)
        && end as f64 / stream.samples_per_second() < stream.duration()
        && buffer.write >= end
        && buffered > 0
        && buffered <= size
        && (buffered > size / 16 || buffer.eof.is_some());
    drop(buffer);
    if wake {
        stream.shared.changed.notify_all();
    }
    ready
}

impl Drop for Alternates {
    fn drop(&mut self) {
        self.pending.stop.request();
        self.wake();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::{MIX_RATE, stream};
    use std::time::{Duration, Instant};

    fn wait(mut ready: impl FnMut() -> bool) {
        let start = Instant::now();
        while !ready() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn standby_waits_for_current_pcm_without_blocking_or_reusing_stale_samples() {
        let stream = stream(64, 4);
        assert!(!prepare(&stream, 0, 2));
        stream.write(&[1; 16], 0);
        let held = stream.lock();
        assert!(!prepare(&stream, 0, 2));
        drop(held);
        assert!(prepare(&stream, 0, 2));
        assert!(prepare(&stream, 8, 2));
        assert!(!prepare(&stream, 2, 2));
        assert!(stream.lock().seek);
        stream.request(false);
        stream.write(&[1; 4], 2);
        assert!(!prepare(&stream, 2, 2));
        stream.lock().eof = Some(6);
        assert!(prepare(&stream, 2, 2));
        assert!(!prepare(&stream, 4, 2));
        assert!(!prepare(&stream, 6, 2));
        stream.stop();
        assert!(!prepare(&stream, 2, 2));
    }

    #[test]
    fn only_current_and_next_reader_stay_open_as_mixes_cycle() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.aac");
        for name in ["main.aac", "1.aac", "2.aac", "3.aac"] {
            fs::copy("tests/replays/channel-change.aac", dir.path().join(name)).unwrap();
        }
        let mut files = Music::default();
        files.set_track("background", main.as_os_str().as_encoded_bytes());
        let duration =
            reader::probe_duration(files.backing_audio(), &DecoderStop::default()).unwrap();
        let choices = Alternates::start(files, MIX_RATE, duration, None).unwrap();
        let loaded = || {
            let state = choices.pending.state.lock().unwrap();
            state
                .choices
                .iter()
                .enumerate()
                .filter_map(|(i, choice)| {
                    matches!(choice.source, Source::File(Some(_))).then_some(i)
                })
                .collect::<Vec<_>>()
        };
        wait(|| loaded() == [1]);
        let mut mix = Mix::Chart;
        assert_eq!(choices.cycle().as_deref(), Some("1.aac"));
        let held = choices.pending.state.lock().unwrap();
        choices.update(&mut mix, 0, 2);
        assert!(matches!(mix, Mix::Chart));
        drop(held);
        wait(|| {
            choices.update(&mut mix, 0, 2);
            loaded() == [1, 2]
        });
        assert!(matches!(mix, Mix::File(_)));
        assert_eq!(choices.cycle().as_deref(), Some("2.aac"));
        wait(|| {
            choices.update(&mut mix, 0, 2);
            loaded() == [2, 3]
        });
        assert_eq!(choices.cycle().as_deref(), Some("3.aac"));
        assert_eq!(choices.cycle().as_deref(), Some("main.aac"));
        wait(|| {
            choices.update(&mut mix, 0, 2);
            loaded() == [1]
        });
        assert!(matches!(mix, Mix::Chart));
    }

    #[test]
    fn disappearing_alternative_leaves_the_chart_playable() {
        let job = Arc::new(Pending::default());
        let worker = Arc::clone(&job);
        let dir = tempfile::tempdir().unwrap();
        let choices = vec![
            Choice {
                path: dir.path().join("main.wav"),
                source: Source::Chart,
            },
            Choice {
                path: dir.path().join("removed.wav"),
                source: Source::File(None),
            },
        ];
        let mixes = Alternates {
            backing: Vec::new(),
            pending: job,
            worker: Some(thread::spawn(move || worker.load(choices, MIX_RATE))),
        };
        wait(|| mixes.pending.state.lock().unwrap().choices.len() == 1);
        assert_eq!(mixes.cycle(), None);
        let mut mix = Mix::Chart;
        mixes.update(&mut mix, 0, 2);
        assert!(matches!(mix, Mix::Chart));
    }
}
