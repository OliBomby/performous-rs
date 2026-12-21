//! Microphone buffering, pitch detection and stereo monitoring.
pub mod sample;
mod worker;
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
pub use worker::{Microphone, Worker, microphone, worker};

mod practice;
pub use practice::{PracticePanel, practice_panel};
#[derive(Debug, Default)]
pub struct Practice {
    text_db: f64,
    frequency: f64,
    meter_left: f32,
    level: f32,
    notes: Vec<PracticeNote>,
}

#[derive(Debug)]
struct PracticeNote {
    x: f32,
    y: f32,
    sharp: bool,
}

#[derive(Copy, Clone, Default)]
pub struct Bin {
    pub real: f32,
    pub imag: f32,
}
#[derive(Clone)]
pub struct Tone {
    pub freq: f64,
    pub db: f64,
    pub stabledb: f64,
    pub harmonics: [f64; 48],
    pub age: usize,
}

use crate::vocals::{frequency_to_note, types::Reading};

const MIN_AGE: usize = 2;
const NOTE_NAMES: [&str; 12] = [
    "C ", "C#", "D ", "D#", "E ", "F ", "F#", "G ", "G#", "A ", "A#", "B ",
];
const NOTE_LINES: [i32; 12] = [0, 0, 1, 1, 2, 3, 3, 4, 4, 5, 5, 6];

impl Practice {
    pub fn caption(&self) -> String {
        let pitch = frequency_to_note(self.frequency, 440.0);
        if pitch.is_nan() {
            return String::new();
        }
        let name = NOTE_NAMES[pitch.round() as usize % 12];
        format!("{name} {} Hz", self.frequency.round())
    }
}

/// Single producer and single consumer. On overflow the producer advances
/// the read cursor before overwriting old samples. Atomic samples keep this
/// safe even if a slow consumer is still copying the discarded window.
pub struct Samples {
    data: Box<[AtomicU32]>,
    read: AtomicU64,
    written: AtomicU64,
}

pub fn new_samples(capacity: usize) -> Samples {
    Samples {
        data: (0..capacity).map(|_| AtomicU32::new(0)).collect(),
        read: AtomicU64::new(0),
        written: AtomicU64::new(0),
    }
}

impl Samples {
    pub fn available(&self) -> usize {
        let start = self.read.load(Ordering::Acquire);
        let end = self.written.load(Ordering::Acquire);
        (end.saturating_sub(start) as usize).min(self.data.len())
    }

    pub fn insert(&self, data: &[f32]) {
        self.insert_channel(data, 1, 0);
    }

    fn insert_channel(&self, data: &[f32], channels: usize, channel: usize) {
        let capacity = self.data.len();
        if capacity == 0 || channel >= channels {
            return;
        }
        let frames = data.len() / channels;
        let count = frames.min(capacity);
        let start = self.written.load(Ordering::Relaxed);
        let end = start + count as u64;
        let oldest = end.saturating_sub(capacity as u64);
        if oldest > self.read.load(Ordering::Acquire) {
            self.read.fetch_max(oldest, Ordering::AcqRel);
        }
        // A callback crosses the end of the ring at most once. Split
        // there so each span can be copied without per-sample wrap checks.
        let (head, tail) = self.data.split_at((start % capacity as u64) as usize);
        let input = &data[(frames - count) * channels..frames * channels];
        let (first, second) = input.split_at(tail.len().min(count) * channels);
        for (span, samples) in [(tail, first), (head, second)] {
            for (slot, frame) in span.iter().zip(samples.chunks_exact(channels)) {
                slot.store(frame[channel].to_bits(), Ordering::Release);
            }
        }
        self.written.store(end, Ordering::Release);
    }

    pub fn read(&self, data: &mut [f32]) -> bool {
        if data.is_empty() {
            return true;
        }
        let start = self.read.load(Ordering::Acquire);
        if data.len() > self.data.len()
            || self.written.load(Ordering::Acquire).saturating_sub(start) < data.len() as u64
        {
            return false;
        }
        let (head, tail) = self
            .data
            .split_at((start % self.data.len() as u64) as usize);
        let (first, rest) = data.split_at_mut(tail.len().min(data.len()));
        for (samples, span) in [(first, tail), (rest, head)] {
            for (sample, slot) in samples.iter_mut().zip(span) {
                *sample = f32::from_bits(slot.load(Ordering::Acquire));
            }
        }
        start == self.read.load(Ordering::Acquire)
    }

    pub fn pop(&self, count: usize) {
        let start = self.read.load(Ordering::Acquire);
        let end = self.written.load(Ordering::Acquire);
        if end > start {
            self.read.fetch_max(
                start.saturating_add(count as u64).min(end),
                Ordering::AcqRel,
            );
        }
    }
}

#[test]
fn capture_windows_preserve_channel_bits_through_wrap_and_overflow() {
    use std::collections::VecDeque;
    for capacity in [0, 1, 3, 16, 200, 2048] {
        let ring = new_samples(capacity);
        let mut expected = VecDeque::new();
        for channels in [1, 2, 3, 4, 8] {
            for frames in [0, 1, 2, 127, 480, 512, 1024, 4097] {
                let input: Vec<_> = (0..frames * channels + channels - 1)
                    .map(|n| f32::from_bits((n as u32).wrapping_mul(0x9e37_79b9)))
                    .collect();
                for channel in 0..channels {
                    ring.insert_channel(&input, channels, channel);
                    expected.extend(
                        input
                            .chunks_exact(channels)
                            .map(|row| row[channel].to_bits()),
                    );
                    expected.drain(..expected.len().saturating_sub(capacity));
                    let mut out = vec![0.; expected.len()];
                    assert_eq!(ring.available(), expected.len());
                    assert!(ring.read(&mut out));
                    assert!(out.iter().map(|x| x.to_bits()).eq(expected.iter().copied()));
                    let consumed = expected.len() / 3;
                    ring.pop(consumed);
                    expected.drain(..consumed);
                }
            }
        }
    }
}

pub struct Monitor {
    rate: f64,
    factor: f64,
    pos: f64,
    pcm: [f32; 4096],
}

pub fn new_monitor(rate: f64) -> Box<Monitor> {
    Box::new(Monitor {
        rate,
        factor: 1.0,
        pos: 0.0,
        pcm: [0.0; 4096],
    })
}

impl Monitor {
    pub fn mix(&mut self, input: &Samples, output: &mut [f32], rate: f64) {
        let size = input.available();
        let frames = output.len() / 2;
        if frames == 0 || !rate.is_finite() || rate <= 0.0 {
            return;
        }
        let count = self.factor * (self.rate / rate) * frames as f64;
        let last = self.pos + self.factor * frames as f64;
        if last >= (self.pcm.len() - 4) as f64 || count >= (self.pcm.len() - 12) as f64 {
            return;
        }
        let required = count as usize + 13;
        if !input.read(&mut self.pcm[..required]) {
            return;
        }
        // Unread samples in the original zero-initialized scratch buffer are silence.
        let used = (last as usize + 5).min(self.pcm.len());
        if required < used {
            self.pcm[required..used].fill(0.0);
        }
        for frame in output.as_chunks_mut::<2>().0 {
            let k = self.pos as usize;
            let x = self.pos - k as f64;
            let mut s = 0.0;
            for j in 0..=4 {
                let v = x - j as f64 + 2.0;
                if let Some(weight) = sample::lanczos::<2>(v) {
                    s += f64::from(self.pcm[k + j]) * weight;
                }
            }
            for sample in frame {
                *sample = (f64::from(*sample) + 5.0 * s) as f32;
            }
            self.pos += self.factor;
        }
        let consumed = self.pos as usize;
        self.pos -= consumed as f64;
        if size > 3000 {
            input.pop(input.available().saturating_sub(700));
            self.factor = 1.0;
        } else {
            input.pop(consumed);
            self.factor = 0.99 * self.factor + 0.01 * if size > 700 { 1.02 } else { 0.98 };
        }
    }
}

const N: usize = 1024;
const HARMONICS: usize = 48;

impl Bin {
    fn butterfly(&mut self, other: &mut Self, weight: Self) {
        let t = other.product(weight);
        other.real = self.real - t.real;
        other.imag = self.imag - t.imag;
        self.real += t.real;
        self.imag += t.imag;
    }

    fn product(self, b: Self) -> Self {
        Self {
            real: self.real * b.real - self.imag * b.imag,
            imag: self.real * b.imag + self.imag * b.real,
        }
    }
}

#[derive(Clone, Copy)]
struct Peak {
    freq: f64,
    db: f64,
}

const EMPTY: Peak = Peak {
    freq: 0.0,
    db: f64::NEG_INFINITY,
};

fn strongest(peaks: &[Peak], pos: usize) -> usize {
    let mut best = pos;
    if peaks[pos - 1].db > peaks[best].db {
        best = pos - 1;
    }
    if peaks[pos + 1].db > peaks[best].db {
        best = pos + 1;
    }
    best
}

pub struct Analyzer {
    rate: f64,
    step: usize,
    peak: f64,
    old_frequency: f64,
    plan: &'static FftPlan,
    bins: Vec<Bin>,
    phase: [f32; N / 2 + 1],
    tones: Vec<Tone>,
    scratch: Vec<Tone>,
}

struct FftPlan {
    window: [f32; N],
    twiddles: [Bin; N],
    reversed: [u16; N / 2],
}

// The FFT length is fixed. Sample rate and step affect only the analyzer
// that consumes each spectrum, so all microphones can share these tables.
static FFT: std::sync::LazyLock<FftPlan> = std::sync::LazyLock::new(|| {
    // Precompute the original single-precision recurrence, including its rounding.
    let mut twiddles = [Bin::default(); N];
    for stage in 1..=N.ilog2() {
        let width = 1 << stage;
        let (imag, real) = (-(TAU / width as f64) as f32).sin_cos();
        let mut w = Bin {
            real: 1.0,
            imag: 0.0,
        };
        for slot in &mut twiddles[width / 2..width] {
            *slot = w;
            w = w.product(Bin { real, imag });
        }
    }
    FftPlan {
        window: std::array::from_fn(|i| {
            (0.53836 - 0.46164 * (TAU * i as f64 / (N - 1) as f64).cos()) as f32
        }),
        twiddles,
        reversed: std::array::from_fn(|i| {
            (i.reverse_bits() >> (usize::BITS + 1 - N.ilog2())) as u16
        }),
    }
});

pub fn new_analyzer(rate: f64, step: usize) -> Analyzer {
    Analyzer {
        rate,
        step: step.clamp(1, N),
        peak: 0.0,
        old_frequency: 0.0,
        plan: &FFT,
        bins: Vec::with_capacity(N),
        phase: [0.0; N / 2 + 1],
        tones: Vec::new(),
        scratch: Vec::new(),
    }
}

impl Analyzer {
    pub fn peak(&self) -> f64 {
        10.0 * self.peak.log10()
    }
    pub fn tones(&self) -> &[Tone] {
        &self.tones
    }
    pub fn fft(&self) -> &[Bin] {
        &self.bins
    }

    pub fn process(&mut self, input: &Samples) {
        let mut pcm = [0.0; N];
        while input.read(&mut pcm) {
            input.pop(self.step);
            for &sample in &pcm[N - self.step..] {
                let p = f64::from(sample * sample);
                self.peak = if p > self.peak { p } else { self.peak * 0.999 };
            }
            self.transform(&pcm);
            self.detect();
        }
    }

    fn transform(&mut self, pcm: &[f32; N]) {
        self.bins.resize(N, Bin::default());
        // Reversing the low bits places the two halves of the input
        // next to one another. Do the first butterfly as we write them.
        let sample = |i: usize| Bin {
            real: pcm[i] * self.plan.window[i],
            imag: 0.0,
        };
        let (pairs, _) = self.bins.as_chunks_mut::<2>();
        for ([a, b], &index) in pairs.iter_mut().zip(&self.plan.reversed) {
            let i = usize::from(index);
            *a = sample(i);
            *b = sample(i + N / 2);
            a.butterfly(b, self.plan.twiddles[1]);
        }
        for stage in 2..=N.ilog2() {
            let width = 1 << stage;
            let half = width / 2;
            for block in self.bins.chunks_exact_mut(width) {
                let (low, high) = block.split_at_mut(half);
                for ((a, b), &w) in low
                    .iter_mut()
                    .zip(high)
                    .zip(&self.plan.twiddles[half..width])
                {
                    a.butterfly(b, w);
                }
            }
        }
    }

    fn detect(&mut self) {
        let bin_width = self.rate / N as f64;
        let step_rate = self.rate / self.step as f64;
        let phase_step = self.step as f64 / N as f64;
        let low = ((45.0 / bin_width) as usize).max(1);
        let high = ((5000.0 / bin_width) as usize).min(N / 2);
        let mut peaks = [EMPTY; N / 2 + 1];
        for (k, peak) in peaks.iter_mut().enumerate().take(high + 1).skip(1) {
            let b = self.bins[k];
            let magnitude = f64::from(b.real.hypot(b.imag));
            let phase = f64::from(b.imag.atan2(b.real)) / TAU;
            let delta = phase - f64::from(self.phase[k]);
            self.phase[k] = phase as f32;
            let freq = step_rate * ((k as f64 * phase_step - delta).round() + delta);
            if freq > 1.0 && magnitude > 0.0001 * N as f64 {
                *peak = Peak {
                    freq,
                    db: 20.0 * (magnitude / N as f64).log10(),
                };
            }
        }
        let mut prev = peaks[0].db;
        for k in 1..high {
            let db = peaks[k].db;
            if db > prev {
                peaks[k - 1] = EMPTY;
            }
            if db < prev {
                peaks[k] = EMPTY;
            }
            prev = db;
        }
        self.scratch.clear();
        for k in (low..high).rev() {
            if peaks[k].db < -60.0 {
                continue;
            }
            let mut divisor = 1;
            let mut best = 0;
            for div in 2..=HARMONICS.min(k / 2) {
                let freq = peaks[k].freq / div as f64;
                let mut score = 0;
                for n in 1..div.min(8) {
                    let p = peaks[strongest(&peaks, k * n / div)];
                    score -= 1;
                    if p.db < -80.0 || (p.freq / n as f64 / freq - 1.0).abs() > 0.03 {
                        continue;
                    }
                    score += if n == 1 { 6 } else { 2 };
                }
                if score > best {
                    best = score;
                    divisor = div;
                }
            }
            let fundamental = peaks[k].freq / divisor as f64;
            let mut count = 0.0;
            let mut freq = 0.0;
            let mut db = peaks[k].db;
            let mut harmonics = [f64::NEG_INFINITY; HARMONICS];
            for n in 1..=divisor {
                let i = strongest(&peaks, k * n / divisor);
                let p = peaks[i];
                if (p.freq / n as f64 / fundamental - 1.0).abs() > 0.03 {
                    continue;
                }
                if p.db > db - 10.0 {
                    db = db.max(p.db);
                    count += 1.0;
                    freq += p.freq / n as f64;
                }
                harmonics[n - 1] = p.db;
                peaks[i] = EMPTY;
            }
            if db > -40.0 - 3.0 * count {
                self.scratch.push(Tone {
                    freq: freq / count,
                    db,
                    stabledb: db,
                    harmonics,
                    age: 0,
                });
            }
        }
        self.merge();
    }

    fn merge(&mut self) {
        // A 5% frequency match is not transitive, so it cannot be passed to
        // sort_by. Merge adjacent runs, keeping equal tones in discovery order.
        let tones = &mut self.scratch;
        let mut width = 1;
        while width < tones.len() {
            for run in tones.chunks_mut(width * 2) {
                let mut right = width;
                let mut left = 0;
                while left < right && right < run.len() {
                    if lower(&run[right], &run[left]) {
                        run[left..=right].rotate_right(1);
                        right += 1;
                    }
                    left += 1;
                }
            }
            width *= 2;
        }
        let mut i = 0;
        for old in &self.tones {
            while i < tones.len() && lower(&tones[i], old) {
                i += 1;
            }
            if let Some(t) = tones.get_mut(i).filter(|t| similar(t.freq, old.freq)) {
                t.age = old.age.saturating_add(1);
                t.stabledb = 0.8 * old.stabledb + 0.2 * t.db;
                t.freq = 0.5 * old.freq + 0.5 * t.freq;
            } else if old.db > -70.0 {
                let mut fading = old.clone();
                fading.db -= 5.0;
                fading.stabledb -= 0.1;
                tones.insert(i, fading);
                i += 1;
            }
        }
        std::mem::swap(&mut self.tones, tones);
    }

    pub fn reading(&mut self, tuning: f64) -> Reading {
        let index = self.find(65.0, 1000.0);
        match self.tones.get(index) {
            Some(tone) => Reading {
                detected: true,
                pitch: frequency_to_note(tone.freq, tuning),
                frequency: tone.freq,
                db: tone.stabledb,
            },
            None => Reading {
                detected: false,
                pitch: f64::NAN,
                frequency: f64::NAN,
                db: f64::NEG_INFINITY,
            },
        }
    }

    /// The meter and staff are drawn per microphone. Only the loudest
    /// microphone supplies the shared caption, with ties going to the first.
    pub fn practice(&mut self, input: &Samples, index: usize, frame: &mut Practice) {
        self.process(input);
        if index == 0 {
            frame.text_db = f64::NEG_INFINITY;
            frame.frequency = 0.0;
        }
        frame.meter_left = -0.4 + index as f32 * 0.08;
        frame.level = (self.peak() / 43.0 + 1.0) as f32;
        frame.notes.clear();
        let best = self.find(65.0, 1000.0);
        let Some(tone) = self.tones.get(best) else {
            return;
        };
        if tone.db > frame.text_db {
            frame.text_db = tone.db;
            frame.frequency = tone.freq;
        }

        for t in &self.tones {
            let pitch = frequency_to_note(t.freq, 440.0);
            if t.age < MIN_AGE || pitch.is_nan() {
                continue;
            }
            let note = pitch.round() as i32;
            let key = (note % 12) as usize;
            // Keep the original unsigned staff index, including its
            // off-screen positions for notes below middle C.
            let staff = ((note / 12 - 5) * 7 + NOTE_LINES[key]) as u32;
            let line = f64::from(staff) + 0.4 * (pitch - pitch.round());
            frame.notes.push(PracticeNote {
                x: (-0.25 + 0.2 * index as f64 + 0.002 * t.stabledb) as f32,
                y: (-0.03 - line * 0.015) as f32,
                sharp: NOTE_NAMES[key].ends_with('#'),
            });
        }
    }

    pub fn find(&mut self, min: f64, max: f64) -> usize {
        let db = self
            .tones
            .iter()
            .map(|t| t.db)
            .fold(f64::NEG_INFINITY, f64::max);
        let mut best = self.tones.len();
        let mut best_score = 0.0;
        for (i, t) in self.tones.iter().enumerate() {
            if t.db < db - 20.0 || t.freq < min || t.age < MIN_AGE {
                continue;
            }
            if t.freq > max {
                break;
            }
            let mut score = t.db - (t.freq - 300.0).abs().max(180.0) / 10.0;
            if self.old_frequency != 0.0 && similar(t.freq, self.old_frequency) {
                score += 10.0;
            }
            if best != self.tones.len() && best_score > score {
                break;
            }
            best = i;
            best_score = score;
        }
        self.old_frequency = self.tones.get(best).map_or(0.0, |t| t.freq);
        best
    }
}

#[test]
fn fft_impulses_in_opposite_halves_keep_their_phase_and_independent_levels() {
    let mut low = new_analyzer(44100., 200);
    let mut high = new_analyzer(48000., 128);
    assert!(std::ptr::eq(low.plan, high.plan));

    let mut pcm = [0.; N];
    pcm[0] = 1.;
    low.transform(&pcm);
    pcm[0] = 0.;
    pcm[N / 2] = 0.5;
    high.transform(&pcm);
    for (i, (a, b)) in low.fft().iter().zip(high.fft()).enumerate() {
        assert_eq!(a.real, low.plan.window[0]);
        assert_eq!(a.imag, 0.);
        let sign = if i % 2 == 0 { 0.5 } else { -0.5 };
        assert_eq!(b.real, sign * high.plan.window[N / 2]);
        assert_eq!(b.imag, 0.);
    }
}

fn similar(a: f64, b: f64) -> bool {
    (a / b - 1.0).abs() < 0.05
}
fn lower(a: &Tone, b: &Tone) -> bool {
    a.freq < b.freq && !similar(a.freq, b.freq)
}

#[cfg(test)]
mod practice_tests {
    use super::*;
    use crate::vocals::note_to_frequency;

    fn tone(pitch: f64, db: f64) -> Tone {
        Tone {
            freq: note_to_frequency(pitch, 440.0),
            db,
            stabledb: db - 5.0,
            harmonics: [f64::NEG_INFINITY; 48],
            age: MIN_AGE,
        }
    }

    #[test]
    fn staff_uses_all_mature_tones_but_requires_a_singing_tone() {
        let input = new_samples(2048);
        let mut analyzer = new_analyzer(48000.0, 200);
        let mut frame = Practice::default();
        analyzer.tones = vec![tone(93.0, -40.0)];
        analyzer.practice(&input, 0, &mut frame);
        assert!(frame.caption().is_empty());
        assert!(frame.notes.is_empty());
        analyzer.tones = vec![
            tone(57.0, -40.0),
            Tone {
                age: 1,
                ..tone(60.0, -35.0)
            },
            tone(69.0, -20.0),
            tone(73.25, -25.0),
            tone(93.0, -40.0),
        ];
        analyzer.peak = 1.0;
        analyzer.practice(&input, 0, &mut frame);
        assert_eq!(frame.caption(), "A  440 Hz");
        assert_eq!(frame.level, 1.0);
        assert_eq!(frame.meter_left, -0.4);
        assert_eq!(frame.notes.len(), 4);
        assert_eq!(
            frame.notes[0].y,
            (-0.03 - f64::from(u32::MAX - 1) * 0.015) as f32
        );
        assert_eq!(frame.notes[1].x, -0.30);
        assert_eq!(frame.notes[1].y, -0.105);
        assert!(!frame.notes[1].sharp);
        assert!(frame.notes[2].sharp);
        assert_eq!(frame.notes[2].y, -0.1365);
        assert_eq!(frame.notes[3].y, -0.315);
    }

    #[test]
    fn caption_uses_peak_db_and_resets_each_frame() {
        let input = new_samples(2048);
        let mut analyzer = new_analyzer(48000.0, 200);
        let mut frame = Practice::default();
        analyzer.tones = vec![tone(70.0, -10.0)];
        analyzer.practice(&input, 0, &mut frame);
        analyzer.tones = vec![tone(69.0, -10.0)];
        analyzer.practice(&input, 1, &mut frame);
        assert_eq!(frame.caption(), "A# 466 Hz");
        assert_eq!(frame.meter_left, -0.32);
        analyzer.tones[0].db = -9.0;
        analyzer.practice(&input, 2, &mut frame);
        assert_eq!(frame.caption(), "A  440 Hz");
        let reading = analyzer.reading(442.0);
        assert!(reading.detected);
        assert_eq!(reading.db, -15.0);
        assert_eq!(reading.pitch, frequency_to_note(440.0, 442.0));
        analyzer.tones.clear();
        analyzer.practice(&input, 0, &mut frame);
        assert!(frame.caption().is_empty());
        assert!(frame.notes.is_empty());
        assert!(!analyzer.reading(440.0).detected);
    }

    #[test]
    fn drum_button_number_wraps_and_releases_are_silent() {
        use crate::{game::practice_sample, input::types::DevType};
        assert_eq!(practice_sample(DevType::DRUMS, 0x103, 1.0), "drum tom1");
        assert_eq!(practice_sample(DevType::DRUMS, 0x105, -0.1), "drum bass");
        assert_eq!(practice_sample(DevType::DRUMS, 2, 0.0), "");
        assert_eq!(practice_sample(DevType::GUITAR, 1, 1.0), "");
    }
}
