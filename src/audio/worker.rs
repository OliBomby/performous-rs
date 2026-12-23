//! Capture writes only to the sample rings. The scoring thread and the
//! practice screen share the analyzer, never the device or the UI.
use super::{Analyzer, Monitor, N, Practice, Reading, Samples, Tone, new_analyzer, new_samples};
use crate::{playback::Output, settings, vocals::Session};
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

struct Input {
    signal: Samples,
    monitor: Samples,
    analyzer: Mutex<Analyzer>,
}

#[derive(Clone)]
pub struct Microphone(Arc<Input>);

pub fn microphone(rate: f64, step: usize) -> Result<Microphone, &'static str> {
    if step == 0 {
        return Err("Analyzer step cannot be zero.");
    }
    if step > N {
        return Err(
            "Analyzer step is larger that FFT_N (ideally it should be less than a fourth of FFT_N).",
        );
    }
    Ok(Microphone(Arc::new(Input {
        signal: new_samples(2 * N),
        monitor: new_samples(4096),
        analyzer: Mutex::new(new_analyzer(rate, step)),
    })))
}

impl Microphone {
    pub fn capture(&self, samples: &[f32], channels: usize, channel: usize) {
        self.0.signal.insert_channel(samples, channels, channel);
        self.0.monitor.insert_channel(samples, channels, channel);
    }

    fn analyzer(&self) -> MutexGuard<'_, Analyzer> {
        self.0.analyzer.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn process(&self) {
        self.analyzer().process(&self.0.signal);
    }

    pub(crate) fn practice(&self, index: usize, frame: &mut Practice) {
        self.analyzer().practice(&self.0.signal, index, frame);
    }

    pub fn reading(&self, tuning: f64) -> Reading {
        self.analyzer().reading(tuning)
    }

    pub fn peak(&self) -> f64 {
        self.analyzer().peak()
    }

    pub fn tones(&self) -> Vec<Tone> {
        self.analyzer().tones().to_vec()
    }
}

impl Monitor {
    pub fn mix_capture(&mut self, mic: &Microphone, output: &mut [f32], rate: f64) {
        self.mix(&mic.0.monitor, output, rate);
    }
}

#[derive(Default)]
pub struct Worker {
    voices: Vec<(Microphone, f64)>,
    quit: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub fn worker() -> Box<Worker> {
    Box::default()
}

impl Worker {
    pub(crate) fn listen(&mut self, mic: &Microphone, tuning: f64) {
        self.voices.push((mic.clone(), tuning));
    }

    pub fn start(&mut self, session: &Session, output: &Output) -> std::io::Result<()> {
        self.run(session.clone(), output.position_reader())
    }

    fn run(
        &mut self,
        session: Session,
        mut position: impl FnMut() -> (f64, f64) + Send + 'static,
    ) -> std::io::Result<()> {
        if self.thread.is_some() {
            return Err(std::io::Error::other("Singing engine already running"));
        }
        let voices = self.voices.clone();
        let quit = Arc::clone(&self.quit);
        quit.store(false, Ordering::Relaxed);
        self.thread = Some(
            thread::Builder::new()
                .name("singing".into())
                .spawn(move || {
                    let mut readings = Vec::with_capacity(voices.len());
                    while !quit.load(Ordering::Relaxed) {
                        for (mic, _) in &voices {
                            mic.process();
                        }
                        let (now, start) = position();
                        let delay = session.delay(now - f64::from(settings::round_trip()));
                        if delay > 0.0 {
                            thread::park_timeout(Duration::from_secs_f64(delay));
                            continue;
                        }
                        readings.clear();
                        readings.extend(voices.iter().map(|(mic, tuning)| mic.reading(*tuning)));
                        session.record_from(&readings, settings::difficulty(), start);
                    }
                })?,
        );
        Ok(())
    }

    pub fn stop(&mut self) -> bool {
        let Some(thread) = self.thread.take() else {
            return true;
        };
        self.quit.store(true, Ordering::Relaxed);
        thread.thread().unpark();
        thread.join().is_ok()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocals::types::Updates;
    use std::sync::mpsc;

    #[test]
    fn interleaved_overflow_retains_the_latest_complete_frames_in_each_ring() {
        assert!(microphone(48000.0, 0).is_err());
        assert!(microphone(48000.0, N + 1).is_err());
        let mic = microphone(48000.0, 200).unwrap();
        let data = (0..5000)
            .flat_map(|i| [-1.0, i as f32, -2.0])
            .chain([-1.0, -3.0])
            .collect::<Vec<_>>();
        mic.capture(&data, 0, 0);
        mic.capture(&data, 3, 3);
        assert_eq!(mic.0.signal.available(), 0);
        mic.capture(&data, 3, 1);
        for (samples, capacity) in [(&mic.0.signal, 2048), (&mic.0.monitor, 4096)] {
            let mut chunk = vec![0.0; capacity];
            assert_eq!(samples.available(), capacity);
            assert!(samples.read(&mut chunk));
            assert!(
                chunk
                    .iter()
                    .copied()
                    .eq((5000 - capacity..5000).map(|i| i as f32))
            );
        }
    }

    #[test]
    fn worker_keeps_mics_and_session_alive_until_the_last_scored_tick() {
        let mut worker = worker();
        let mut session = Session::default();
        let pcm: Vec<_> = (0..2048)
            .flat_map(|i| {
                [
                    (i as f32 * std::f32::consts::TAU * 440.0 / 48000.0).sin() * 0.25,
                    0.0,
                ]
            })
            .collect();
        for channel in 0..2 {
            let mic = microphone(48000.0, 200).unwrap();
            mic.capture(&pcm, 2, channel);
            worker.listen(&mic, 440.0);
            session.add(Vec::new(), 1.0, 0.03);
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let mut signal = Some(tx);
        let mut remaining = 3;
        worker
            .run(session.clone(), move || {
                if remaining > 0 {
                    remaining -= 1;
                    // The first tick precedes the playback start.
                    return (1.0, 0.01);
                }
                if let Some(tx) = signal.take() {
                    tx.send(()).unwrap();
                }
                (f64::NAN, 0.)
            })
            .unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(worker.run(Session::default(), || (0., 0.)).is_err());
        assert!(worker.stop());
        assert!(worker.stop());
        let mut updates = Updates::default();
        session.receive(&mut updates);
        assert_eq!(updates.frames.len(), 6);
        assert!(updates.frames[..2].iter().all(|f| f.frequency.is_nan()));
        for pair in updates.frames[2..].as_chunks::<2>().0 {
            assert_eq!((pair[0].player, pair[1].player), (0, 1));
            assert!((pair[0].frequency - 440.0).abs() < 1.0);
            assert!(pair[1].frequency.is_nan());
        }
    }

    #[test]
    fn device_and_session_can_be_released_while_the_worker_waits() {
        let mut worker = worker();
        for _ in 0..10 {
            worker
                .start(&Session::default(), &Output::default())
                .unwrap();
            assert!(worker.stop());
        }
        worker
            .start(&Session::default(), &Output::default())
            .unwrap();
    }
}
