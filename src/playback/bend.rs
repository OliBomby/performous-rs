//! A pair of moving delays changes pitch without changing the song cursor.
//! The heads are 20 ms apart and crossfade over 5 ms at each wrap.
pub(super) struct Bend {
    history: Box<[[f32; 2]]>,
    frames: usize,
    phase: f64,
    wet: f32,
    next: i64,
}

impl Bend {
    pub fn new(rate: u32) -> Self {
        Self {
            history: vec![[0.; 2]; (rate / 40) as usize + 2].into_boxed_slice(),
            frames: 0,
            phase: 0.,
            wet: 0.,
            next: -1,
        }
    }

    pub fn active(&self, pitch: f64) -> bool {
        pitch != 0. || self.wet > 0.
    }

    fn tap(&self, delay: f64) -> [f32; 2] {
        let n = self.history.len();
        let i = (self.frames + n - delay as usize) % n;
        let j = (i + n - 1) % n;
        let f = delay.fract() as f32;
        std::array::from_fn(|c| self.history[i][c] * (1. - f) + self.history[j][c] * f)
    }

    pub fn apply(&mut self, audio: &mut [f32], position: i64, pitch: f64) {
        if self.next != position {
            self.frames = 0;
            self.phase = 0.;
            self.wet = 0.;
        }
        self.next = position + audio.len() as i64;
        let hop = ((self.history.len() - 2) as f64 * 0.8).max(1.);
        // Positive deflection lowers the stem by up to two semitones.
        let pitch = if pitch.is_finite() {
            pitch.clamp(-1., 1.)
        } else {
            0.
        };
        let step = (1. - (-pitch / 6.).exp2()) / hop;
        let fade = (4. / hop) as f32;
        for frame in audio.as_chunks_mut::<2>().0 {
            self.history[self.frames % self.history.len()] = *frame;
            let delay = self.phase * hop;
            // A seek starts with dry audio until each head has enough history.
            let available = self.frames as f64 - delay;
            let ready = |frames: f64| (frames as f32 * fade).clamp(0., 1.);
            let wet = self.wet * ready(available);
            let blend = (1. - 4. * self.phase as f32).max(0.) * ready(available - hop);
            let a = self.tap(delay);
            let b = if blend > 0. { self.tap(delay + hop) } else { a };
            for c in 0..2 {
                let shifted = a[c] + (b[c] - a[c]) * blend;
                frame[c] += (shifted - frame[c]) * wet;
            }
            self.frames += 1;
            self.phase = (self.phase + step).rem_euclid(1.);
            self.wet = (self.wet + if pitch == 0. { -fade } else { fade }).clamp(0., 1.);
        }
    }
}

#[test]
fn bends_in_both_directions_are_independent_of_callback_size_and_seek_history() {
    let mut whole = Bend::new(48000);
    let mut split = Bend::new(48000);
    let mut one: Vec<_> = (0..48000).map(|i| (i % 997) as f32 / 997.).collect();
    let mut many = one.clone();
    whole.apply(&mut one, 0, -0.75);
    for (i, chunk) in many.chunks_mut(256).enumerate() {
        split.apply(chunk, i as i64 * 256, -0.75);
    }
    assert_eq!(one, many);
    let mut silence = [0.; 4096];
    whole.apply(&mut silence, 12000, 1.);
    assert_eq!(silence, [0.; 4096]);
}
