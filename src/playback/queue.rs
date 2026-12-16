//! The device callback polls the pending song without ever joining a decoder.
//! Loading another song on the UI thread reclaims retired and replaced readers.
use super::ffi::{Poll, Preparation};
use super::{AudioReader, Mixer, Output, Ticket, Transport, mixer, transport};
use super::{Preview, Stream, tempo::Detector};
use crate::logging::{
    self,
    ffi::{Level, System},
};

pub struct Music {
    time: Transport,
    mixer: Mixer,
    tracks: Vec<Track>,
    detector: Option<Detector>,
}

struct Track {
    name: String,
    reader: AudioReader,
}

pub fn music(rate: u32, preview: bool, suppress: bool, fade: f64, start: f64) -> Box<Music> {
    let time = transport(rate, preview, suppress);
    time.seek(start);
    Box::new(Music {
        time,
        mixer: mixer(rate, fade),
        tracks: Vec::new(),
        detector: None,
    })
}

impl Music {
    pub(crate) fn backing_duration(&self) -> Option<f64> {
        self.tracks
            .iter()
            .find(|track| track.name == "background")
            .map(|track| track.reader.samples().container_duration)
    }

    pub(crate) fn cue(&self, seconds: f64) {
        self.time.seek(seconds);
    }

    pub fn analyze_preview(&mut self, preview: &Preview, rate: u32) {
        if let Some(track) = self.tracks.iter().find(|t| t.name == "background") {
            let size = track.reader.samples().lock().data.len() / 2;
            self.detector = Detector::for_preview(preview, rate, size);
        }
    }

    pub(super) fn attach_file(&mut self, name: String, reader: AudioReader) {
        self.mixer
            .attach(&mut self.time, name.clone(), reader.samples());
        self.tracks.push(Track { name, reader });
    }
}

struct Decoders {
    ticket: Ticket,
    tracks: Vec<Track>,
}

impl Drop for Decoders {
    fn drop(&mut self) {
        // Wake every stem before the first reader joins its worker.
        for track in &mut self.tracks {
            track.reader.cancel();
        }
    }
}

struct Preload {
    next: usize,
    label: usize,
    started: Vec<u8>,
}

#[derive(Default)]
pub struct Queue {
    songs: Vec<Decoders>,
    pending: Option<Preload>,
    detector: Option<Detector>,
}

impl Queue {
    #[expect(clippy::boxed_local, reason = "CXX transfers the opaque Music by Box")]
    pub fn enqueue(&mut self, output: &Output, song: Box<Music>) {
        let label = std::ptr::from_ref(&*song).addr();
        if let Some(Preload { label: old, .. }) = self.pending.take() {
            logging::record(
                System::AUDIO,
                Level::Debug,
                format!("earlier music still preloading, disposing {old:#x}").as_bytes(),
            );
        }
        let Music {
            time,
            mixer,
            tracks,
            detector,
        } = *song;
        // Only this producer path and desktop teardown may join workers.
        self.detector = detector;
        let ticket = output.enqueue(time, mixer);
        self.songs.retain(|d| !d.ticket.expired());
        self.songs.push(Decoders { ticket, tracks });
        // The device callback only hands off the completion text. Format
        // it here, before the first block, with the original song identity.
        self.pending = Some(Preload {
            next: 0,
            label,
            started: format!("preload done -> playing: {label:#x}").into_bytes(),
        });
    }

    /// The callback holds the queue lock across the PCM handoff. Resume
    /// immediately after that track, but restart at zero on a later block
    /// when a decoder has not reached the preload watermark yet.
    pub fn poll(&mut self, output: &Output, analyze: bool) -> Poll {
        let mut ready = false;
        if let Some(Preload { next, .. }) = &mut self.pending {
            let Some(song) = self.songs.last() else {
                return Poll::Idle;
            };
            while let Some(track) = song.tracks.get(*next) {
                let status = song.ticket.prepare(track.reader.samples(), &track.name);
                if status == Preparation::Waiting {
                    *next = 0;
                    break;
                }
                *next += 1;
                if analyze && status == Preparation::Analyze {
                    return Poll::Preview;
                }
            }
            ready = *next == song.tracks.len();
        }
        // Even when a new track is waiting, apply commands to the old one.
        if output.update(ready) {
            if let Some(preload) = self.pending.take() {
                logging::record_message(System::AUDIO, Level::Debug, preload.started);
            }
            Poll::Started
        } else {
            Poll::Idle
        }
    }

    pub(super) fn update(&mut self, output: &Output) {
        while self.poll(output, self.detector.is_some()) == Poll::Preview {
            if let Some(stream) = Self::preview_stream(&self.songs, self.pending.as_ref())
                && let Some(detector) = &mut self.detector
            {
                detector.submit(stream, crate::settings::music_volume(true) as f32 / 100.);
            }
        }
    }

    fn preview_stream<'a>(songs: &'a [Decoders], pending: Option<&Preload>) -> Option<&'a Stream> {
        let index = pending?.next.checked_sub(1)?;
        Some(songs.last()?.tracks.get(index)?.reader.samples())
    }

    #[cfg(feature = "native-tests")]
    pub fn preview_pcm(&self) -> Vec<f32> {
        let Some(stream) = Self::preview_stream(&self.songs, self.pending.as_ref()) else {
            return Vec::new();
        };
        let size = stream.lock().data.len() / 2;
        let mut mono = vec![0.0; size];
        stream.preview(
            &mut mono,
            crate::settings::music_volume(true) as f32 / 100.0,
        );
        mono
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::output;

    #[test]
    fn only_enqueue_reclaims_displaced_and_retired_decoders() {
        let output = output();
        let mut q = Queue::default();
        let silence = || music(48000, false, false, 0.0, 0.0);
        q.enqueue(&output, silence());
        let next = silence();
        let expected = format!("preload done -> playing: {next:p}");
        q.enqueue(&output, next);
        assert_eq!(q.pending.as_ref().unwrap().started, expected.as_bytes());
        assert_eq!(q.songs.len(), 1);
        assert_eq!(q.poll(&output, true), Poll::Started);
        assert!(q.pending.is_none());
        assert_eq!(q.poll(&output, true), Poll::Idle);
        output.music(&mut [0.0; 512]);
        assert_eq!(q.songs.len(), 1);
        q.enqueue(&output, silence());
        assert_eq!(q.songs.len(), 1);
    }
}
