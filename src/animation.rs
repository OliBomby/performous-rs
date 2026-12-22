//! Timed transitions. Use `get` to advance a value and `peek` to draw it
//! without changing the next simulation step.
use std::cell::Cell;

/// One monotonic origin for every frame deadline, input timestamp and
/// animation on the desktop. Only elapsed nanoseconds enter game logic.
pub(crate) fn steady_ticks() -> i64 {
    use std::{sync::LazyLock, time::Instant};
    static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
    ORIGIN.elapsed().as_nanos().min(i64::MAX as u128) as i64
}

pub fn advance(value: f64, target: f64, rate: f64, duration: f64) -> f64 {
    let diff = value - target;
    let adjustment = (rate * duration.clamp(0.0, 1.0)).min(diff.abs());
    if diff > 0.0 {
        value - adjustment
    } else {
        value + adjustment
    }
}

// IEEE remainder uses the nearest even quotient, including at a half turn.
pub(crate) fn remainder(delta: f64, period: f64) -> f64 {
    let reduced = delta % (period * 2.0);
    reduced - period * (reduced / period).round_ties_even()
}

#[cfg(test)]
thread_local! {
    pub(crate) static WALL: Cell<i64> = const { Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    static REPLAY: Cell<Option<i64>> = const { Cell::new(None) };
}

/// Only animation reads on the replay thread observe scripted time.
/// Frame pacing and input polling always use the running clock.
#[cfg(test)]
pub(crate) fn replay_time(nanoseconds: i64) {
    REPLAY.set(Some(nanoseconds));
}

#[cfg(test)]
pub(crate) fn resume_time() {
    REPLAY.set(None);
}

pub(crate) fn ticks() -> i64 {
    #[cfg(test)]
    if let Some(time) = REPLAY.get() {
        return time;
    }
    #[cfg(test)]
    return WALL.get();
    #[cfg(not(test))]
    steady_ticks()
}

#[derive(Clone)]
pub(crate) struct Animation {
    pub value: Cell<f64>,
    pub target: f64,
    rate: f64,
    last: Cell<i64>,
}

impl Animation {
    pub fn new(value: f64, rate: f64) -> Self {
        Self {
            value: Cell::new(value),
            target: value,
            rate,
            last: Cell::new(ticks()),
        }
    }

    /// Counts elapsed seconds with the same one-second cap per read as AnimValue.
    pub fn timer() -> Self {
        let mut clock = Self::new(0.0, 1.0);
        clock.target = f64::INFINITY;
        clock
    }

    pub fn set_rate(&mut self, rate: f64) {
        self.rate = rate;
    }

    pub fn step(&mut self, value: f64) {
        self.target = value;
        self.value.set(value);
    }

    fn at(&self, now: i64) -> f64 {
        let elapsed = now.saturating_sub(self.last.get()) as f64 / 1e9;
        advance(self.value.get(), self.target, self.rate, elapsed)
    }

    pub fn peek(&self) -> f64 {
        self.at(ticks())
    }

    pub fn get(&self) -> f64 {
        let now = ticks();
        let next = self.at(now);
        self.last.set(now);
        self.value.set(next);
        next
    }
}

#[test]
fn replay_time_is_local_to_its_thread_and_independent_of_frame_deadlines() {
    let before = steady_ticks();
    WALL.set(17);
    replay_time(5_000_000_000);
    let elapsed = Animation::timer();
    replay_time(5_299_000_000);
    assert_eq!(elapsed.get(), 0.299);
    assert_eq!(std::thread::spawn(ticks).join().unwrap(), 0);
    replay_time(-1);
    assert_eq!(elapsed.get(), 0.299);
    resume_time();
    assert_eq!(ticks(), 17);
    assert!(steady_ticks() >= before);
}
