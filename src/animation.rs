//! Linear transitions measured from the last change. Sampling is read-only.

#[cfg(test)]
use std::cell::Cell;

/// One monotonic origin for every frame deadline, input timestamp and
/// animation on the desktop. Only elapsed nanoseconds enter game logic.
pub(crate) fn steady_ticks() -> i64 {
    use std::{sync::LazyLock, time::Instant};
    static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
    ORIGIN.elapsed().as_nanos().min(i64::MAX as u128) as i64
}

/// Convert a driver's wrapping millisecond timestamp to steady nanoseconds.
pub(crate) fn event_ticks(now: i64, driver_now: u32, timestamp: u32) -> i64 {
    // A driver clock sampled just ahead of us must not look 49 days old.
    let age = (driver_now.wrapping_sub(timestamp) as i32).max(0);
    now - i64::from(age) * 1_000_000
}

#[test]
fn queued_events_keep_their_age_across_clock_wrap() {
    assert_eq!(event_ticks(100_000_000, 4, u32::MAX - 5), 90_000_000);
    assert_eq!(event_ticks(100_000_000, 4, 5), 100_000_000);
}

pub fn advance(value: f64, target: f64, rate: f64, duration: f64) -> f64 {
    let diff = value - target;
    let adjustment = (rate * duration.max(0.0)).min(diff.abs());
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

pub(crate) fn ticks() -> i64 {
    #[cfg(test)]
    return WALL.get();
    #[cfg(not(test))]
    steady_ticks()
}

#[derive(Clone)]
pub(crate) struct Animation {
    start: f64,
    target: f64,
    rate: f64,
    since: i64,
}

impl Animation {
    pub fn new(value: f64, rate: f64) -> Self {
        Self {
            start: value,
            target: value,
            rate,
            since: ticks(),
        }
    }

    pub fn timer() -> Self {
        Self {
            target: f64::INFINITY,
            ..Self::new(0., 1.)
        }
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub(crate) fn set_target(&mut self, target: f64) {
        if self.target != target {
            self.rebase();
            self.target = target;
        }
    }

    pub(crate) fn set_rate(&mut self, rate: f64) {
        self.rebase();
        self.rate = rate;
    }

    fn rebase(&mut self) {
        let now = ticks();
        self.start = self.at(now);
        self.since = now;
    }

    /// Restart at a new value while keeping the current destination.
    pub fn restart(&mut self, value: f64) {
        self.start = value;
        self.since = ticks();
    }

    pub fn step(&mut self, value: f64) {
        self.target = value;
        self.restart(value);
    }

    fn at(&self, now: i64) -> f64 {
        let elapsed = now.saturating_sub(self.since) as f64 / 1e9;
        advance(self.start, self.target, self.rate, elapsed)
    }

    pub fn get(&self) -> f64 {
        self.at(ticks())
    }
}

#[test]
fn sampling_frequency_cannot_change_elapsed_time_or_retargeting() {
    WALL.set(0);
    let mut timer = Animation::timer();
    let mut motion = Animation::new(0., 2.);
    motion.set_target(10.);
    let mut unseen = motion.clone();
    for i in 1..=30 {
        WALL.set(i * 100_000_000);
        assert_eq!(motion.get(), 2. * timer.get());
    }
    assert_eq!(unseen.get(), 6.);
    unseen.set_target(0.);
    motion.set_target(0.);
    timer.restart(0.);
    WALL.set(3_250_000_000);
    assert_eq!(timer.get(), 0.25);
    assert_eq!(motion.get(), 5.5);
    assert_eq!(unseen.get(), motion.get());
}
