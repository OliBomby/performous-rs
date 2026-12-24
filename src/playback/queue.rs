//! The device callback polls the pending song without ever joining a decoder.
//! Loading another song on the UI thread reclaims retired and replaced readers.
use super::alternates::Alternates;
use super::types::Preparation;
use super::{AudioReader, Mixer, Output, Ticket, Transport, mixer, transport};
use super::{Preview, tempo::Detector};
use crate::library::types::Music as Files;
use crate::logging::{
    self,
    types::{Level, System},
};

pub struct Music {
    time: Transport,
    pub(super) mixer: Mixer,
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
    pub(crate) fn song_gap(&self) -> super::SongGap {
        self.time.gap.clone()
    }

    pub(crate) fn backing_duration(&self) -> Option<f64> {
        self.tracks
            .iter()
            .find(|track| track.name == "background")
            .map(|track| track.reader.samples().container_duration)
    }

    pub(super) fn load_alternates(&mut self, files: &Files, rate: u32) {
        let Some(duration) = self.backing_duration() else {
            return;
        };
        let instrumental = self
            .tracks
            .iter()
            .enumerate()
            .find(|(_, track)| track.name == "Instrumental")
            .map(|(index, track)| (index, track.reader.samples().container_duration));
        // Only chart tracks belong to the startup barrier. A slow directory
        // scan or a missing optional mix must never delay the first block.
        self.time.alternates = Alternates::start(files.clone(), rate, duration, instrumental);
    }

    pub(crate) fn cue(&self, seconds: f64) {
        self.time.seek(seconds);
    }

    pub(crate) fn analyze_preview(&mut self, preview: &Preview, rate: u32) {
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
    pub fn enqueue(&mut self, output: &Output, song: Box<Music>) {
        let label = std::ptr::from_ref(&*song).addr();
        if let Some(Preload { label: old, .. }) = self.pending.take() {
            logging::record(
                System::Audio,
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
            label,
            started: format!("preload done -> playing: {label:#x}").into_bytes(),
        });
    }

    // Recheck all stems on each block. A seek can change the required
    // position while the last stem is still preloading.
    fn ready(&mut self) -> bool {
        let Some(song) = self.songs.last() else {
            return false;
        };
        for track in &song.tracks {
            let stream = track.reader.samples();
            match song.ticket.prepare(stream, &track.name) {
                Preparation::Waiting => return false,
                Preparation::Analyze => {
                    if let Some(detector) = &mut self.detector {
                        detector.submit(stream, crate::settings::music_volume(true) as f32 / 100.);
                    }
                }
                Preparation::Ready => {}
            }
        }
        true
    }

    pub(super) fn update(&mut self, output: &Output) {
        // Apply commands to the old song even while its replacement loads.
        let ready = self.pending.is_some() && self.ready();
        if output.update(ready)
            && let Some(preload) = self.pending.take()
        {
            logging::record_message(System::Audio, Level::Debug, preload.started);
        }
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
        q.update(&output);
        assert!(q.pending.is_none());
        q.update(&output);
        output.music(&mut [0.0; 512]);
        assert_eq!(q.songs.len(), 1);
        q.enqueue(&output, silence());
        assert_eq!(q.songs.len(), 1);
    }
}
