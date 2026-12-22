//! A preview owns one snapshot of its background stem. Build the detector on
//! the analysis thread. The mixer hands off samples without waiting for it.
use super::{PAGE_SAMPLES, Page, Preview, Stream};

use crate::logging::{
    self,
    types::{Level, System},
};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread::{self, JoinHandle},
};

pub(super) const HOP: usize = 768;

struct Snapshot {
    stereo: Vec<i16>,
    volume: f32,
}

// A detector consumes its preallocated snapshot once, in the audio callback.
struct Prepared(Vec<i16>);

impl Prepared {
    fn new(frames: usize) -> Self {
        let mut stereo = vec![0; 2 * frames];
        // Touch each page on the loader. The callback replaces the marker
        // with either live audio or a single zero for an untouched page.
        for page in stereo.chunks_mut(PAGE_SAMPLES) {
            page[0] = 1;
        }
        Self(stereo)
    }

    fn capture(self, ring: &super::Buffer, volume: f32) -> Snapshot {
        let Self(mut stereo) = self;
        let size = stereo.len();
        if ring.silent_pages == 0 {
            stereo.copy_from_slice(&ring.data[..size]);
        } else {
            for (page, dest) in stereo.chunks_mut(PAGE_SAMPLES).enumerate() {
                if ring.pages[page] == Page::Live {
                    let base = page * PAGE_SAMPLES;
                    dest.copy_from_slice(&ring.data[base..base + dest.len()]);
                } else {
                    dest[0] = 0;
                }
            }
        }
        Snapshot { stereo, volume }
    }
}

pub(super) fn downmix(stereo: &[i16], out: &mut [f32], volume: f32) {
    for (frame, dest) in stereo.as_chunks::<2>().0.iter().zip(out) {
        *dest = ((super::sample(frame[0]) + super::sample(frame[1])) / 2.0) / volume;
    }
}

fn report(error: impl std::fmt::Display) {
    logging::record(
        System::AUDIO,
        Level::Warning,
        format!("Preview analysis failed: {error}").as_bytes(),
    );
}

impl Preview {
    fn analyze(&self, rate: u32, pcm: Snapshot, cancel: &AtomicBool) -> Result<(), &'static str> {
        if rate == 0 {
            return Err("Invalid preview tempo settings");
        }
        // aubio_tempo's "default" is specflux. The generic OnsetMode
        // default selects a different algorithm.
        let mut tempo = aubio::Tempo::new(aubio::OnsetMode::SpecFlux, 2 * HOP, HOP, rate)
            .map_err(|_| "Cannot initialize preview tempo detection")?;
        let mut detected = Vec::new();
        let mut first_period = 0.;
        let mut block = [0.; HOP];
        for stereo in pcm.stereo.as_chunks::<{ 2 * HOP }>().0 {
            if cancel.load(Ordering::Relaxed) {
                return Ok(());
            }
            downmix(stereo, &mut block, pcm.volume);
            if tempo
                .do_result(&block[..])
                .map_err(|_| "Invalid preview tempo block")?
                != 0.
            {
                let time = tempo.get_last_s();
                if detected.is_empty() {
                    first_period = f64::from(tempo.get_period_s());
                }
                detected.push(f64::from(time));
            }
        }
        self.publish(&detected, first_period);
        Ok(())
    }
}

pub(super) struct Detector {
    pending: Option<(SyncSender<Snapshot>, Prepared)>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Detector {
    pub(super) fn for_preview(preview: &Preview, rate: u32, size: usize) -> Option<Self> {
        let timeline = preview.clone();
        Self::start(size, move |pcm, stop| {
            if let Err(e) = timeline.analyze(rate, pcm, stop) {
                report(e);
            }
        })
        .map_err(report)
        .ok()
    }

    fn start(
        size: usize,
        analyze: impl FnOnce(Snapshot, &AtomicBool) + Send + 'static,
    ) -> io::Result<Self> {
        let (send, receive) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&stop);
        let worker = thread::Builder::new().name("tempo".into()).spawn(move || {
            if let Ok(pcm) = receive.recv()
                && !cancel.load(Ordering::Relaxed)
            {
                analyze(pcm, &cancel);
            }
        })?;
        Ok(Self {
            pending: Some((send, Prepared::new(size))),
            stop,
            worker: Some(worker),
        })
    }

    // Keep the prepared storage for a later block if the decoder is busy.
    pub(super) fn submit(&mut self, stream: &Stream, volume: f32) -> bool {
        let Some((send, prepared)) = self.pending.take() else {
            return true;
        };
        let Some(ring) = super::try_lock(&stream.shared.state) else {
            self.pending = Some((send, prepared));
            return false;
        };
        let snapshot = prepared.capture(&ring, volume);
        drop(ring);
        let _ = send.try_send(snapshot);
        true
    }
}

impl Drop for Detector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.pending.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::{stream, types::Action};
    use std::{sync::mpsc, thread, time::Duration};

    #[test]
    fn detector_receives_only_one_complete_snapshot_on_its_own_thread() {
        let audio = stream(8, 48000);
        audio.write(&[12000, 3000, -9000, 0, 5000, 7500], 0);
        let mut reference = vec![0.; 4];
        audio.preview(&mut reference, 0.5);
        let (send, receive) = mpsc::channel();
        let mut detector = Detector::start(4, move |pcm, _| {
            let mut mono = vec![0.; pcm.stereo.len() / 2];
            downmix(&pcm.stereo, &mut mono, pcm.volume);
            send.send((mono, thread::current().id())).unwrap();
        })
        .unwrap();
        let writer = audio.lock();
        assert!(!detector.submit(&audio, 0.5));
        drop(writer);
        assert!(detector.submit(&audio, 0.5));
        detector.submit(&audio, 0.1);
        let (snapshot, worker) = receive.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_ne!(thread::current().id(), worker);
        assert_eq!(snapshot, reference);
        assert_eq!(
            snapshot,
            [
                12000.0_f32 / 32767.0 + 3000.0 / 32767.0,
                -9000.0 / 32767.0,
                5000.0 / 32767.0 + 7500.0 / 32767.0,
                0.0,
            ]
        );
        drop(detector);
        assert!(receive.try_recv().is_err());
    }

    #[test]
    fn preview_copies_only_live_pages_including_a_short_final_page() {
        let n = 2 * PAGE_SAMPLES + 2;
        let s = stream(n, 48000);
        for pass in 0..2 {
            let pos = pass * n as i64;
            let mut reference = vec![0; n];
            if pass == 0 {
                reference[..2].copy_from_slice(&[-2, 313]);
                s.write(&reference[..2], 0);
            } else {
                s.read(&mut [], pos, 1.);
                assert_eq!(s.request(false).action, Action::Seek);
            }
            s.write(&[12000, -700], pos + n as i64 - 2);
            reference[n - 2..].copy_from_slice(&[12000, -700]);
            let (send, receive) = mpsc::channel();
            let mut detector =
                Detector::start(n / 2, move |pcm, _| send.send(pcm.stereo).unwrap()).unwrap();
            detector.submit(&s, 1.);
            assert_eq!(
                receive.recv_timeout(Duration::from_secs(2)).unwrap(),
                reference
            );
            assert_eq!(s.lock().silent_pages, 1 + pass as usize);
        }
    }

    #[test]
    fn replacing_an_unstarted_preview_does_not_run_analysis() {
        let (send, receive) = mpsc::channel();
        let detector = Detector::start(4, move |_, _| {
            let _ = send.send(());
        })
        .unwrap();
        drop(detector);
        assert_eq!(receive.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}
