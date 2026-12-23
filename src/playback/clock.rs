//! Slew the system clock towards each audio block. Never advance past the
//! last block submitted to the device, including while playback is paused.
use std::sync::{
    Mutex, TryLockError,
    atomic::{AtomicU64, Ordering},
};
use std::time::Instant;

pub struct AudioClock {
    state: Mutex<Base>,
    // Stored separately so the output callback can extend the block without
    // waiting for a position query on the scoring or render thread.
    end: AtomicU64,
}

struct Base {
    time: Instant,
    position: f64,
    skew: f64,
    dither: fastrand::Rng,
}

pub(crate) fn audio_clock() -> AudioClock {
    AudioClock {
        state: Mutex::new(Base {
            time: Instant::now(),
            position: 0.0,
            skew: 0.0,
            dither: fastrand::Rng::new(),
        }),
        end: AtomicU64::new(0.0_f64.to_bits()),
    }
}

impl AudioClock {
    fn end(&self) -> f64 {
        f64::from_bits(self.end.load(Ordering::Acquire))
    }

    fn at(&self, base: &Base, now: Instant) -> f64 {
        let nanos = now.saturating_duration_since(base.time).as_nanos() as f64;
        // std::chrono adds the two durations in their common nanosecond
        // period before converting the sum to seconds. Preserve that rounding.
        let time = (base.position * 1e9 + (1.0 + base.skew) * nanos) / 1e9;
        time.min(self.end())
    }

    pub fn position(&self) -> f64 {
        let base = self.state.lock().unwrap_or_else(|p| p.into_inner());
        self.at(&base, Instant::now())
    }

    pub fn sync(&self, audio: f64, length: f64) {
        // The audio callback never seeds a generator or shares one with rendering.
        self.update(audio, length, Instant::now, |rng| length * 0.1 * rng.f64());
    }

    fn update(
        &self,
        audio: f64,
        length: f64,
        now: impl FnOnce() -> Instant,
        dither: impl FnOnce(&mut fastrand::Rng) -> f64,
    ) {
        let end = audio + length;
        let mut base = match self.state.try_lock() {
            Ok(base) => base,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                // Exactly one writer per stream. Readers never modify the bound.
                if end > self.end() {
                    self.end.store(end.to_bits(), Ordering::Release);
                }
                return;
            }
        };
        let now = now();
        let system = self.at(&base, now);
        let diff = audio - system;
        base.time = now;
        if end > self.end() && diff.abs() < 0.1 {
            base.position = system;
            let adjustment = if diff < dither(&mut base.dither) {
                -0.001
            } else {
                0.001
            };
            base.skew = (base.skew + adjustment).clamp(-0.01, 0.01);
        } else {
            base.position = audio;
            base.skew = 0.0;
        }
        self.end.store(end.to_bits(), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stalled_reader_does_not_block_audio_or_move_the_bound_backwards() {
        let clock = audio_clock();
        let base = clock.state.lock().unwrap();
        clock.update(1.0, 0.25, || unreachable!(), |_| unreachable!());
        clock.update(-1.0, 0.25, || unreachable!(), |_| unreachable!());
        assert_eq!(clock.at(&base, base.time + Duration::from_secs(2)), 1.25);
        assert_eq!(base.skew, 0.0);
    }

    #[test]
    fn seeks_step_while_small_errors_slew_and_pause_at_the_end() {
        let clock = audio_clock();
        let start = Instant::now();
        clock.update(-1.0, 0.25, || start, |_| unreachable!());
        assert_eq!(clock.at(&clock.state.lock().unwrap(), start), -1.0);
        clock.update(3.0, 0.25, || start, |_| unreachable!());
        for i in 1..=16 {
            clock.update(3.0 + f64::from(i) / 1000.0, 0.25, || start, |_| 0.0);
        }
        {
            let state = clock.state.lock().unwrap();
            assert_eq!(state.skew, 0.01);
            assert_eq!(clock.at(&state, start + Duration::from_millis(100)), 3.101);
            assert_eq!(clock.at(&state, start + Duration::from_secs(10)), 3.266);
        }
        clock.update(3.01, 0.25, || start, |_| unreachable!());
        assert_eq!(clock.state.lock().unwrap().skew, 0.0);
        clock.update(3.011, 0.25, || start, |_| 0.002);
        assert_eq!(clock.state.lock().unwrap().skew, -0.001);
    }

    #[test]
    fn original_clock_trace_across_jitter_and_repeated_seeks() {
        let clock = audio_clock();
        let start = Instant::now();
        let mut hash = 0xcbf29ce484222325_u64;
        for i in 0..8192_u64 {
            let time = start + Duration::from_nanos(i * 10_000_000 + i * 137 % 65537);
            let audio = (i % 1024) as f64 * 0.01 - 1.0;
            clock.update(
                audio,
                0.01,
                || time,
                |_| 0.01 * 0.1 * (i * 173 % 1024) as f64 / 1023.0,
            );
            let state = clock.state.lock().unwrap();
            for nanos in [0, 3_781_392, 10_252_678] {
                let position = clock.at(&state, time + Duration::from_nanos(nanos));
                hash = (hash ^ position.to_bits()).wrapping_mul(1099511628211);
            }
        }
        // Fixed timestamps and dither make the clock trace reproducible.
        assert_eq!(hash, 0xd5f3fd716baa1d59);
    }
}
