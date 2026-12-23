//! Frame and song loader checkpoint timings, using the desktop's steady clock.
use std::fmt::Write;

#[derive(Default)]
struct Checkpoint {
    name: String,
    count: u64,
    total: f64,
    peak: f64,
}

#[derive(Default)]
pub struct Profile {
    previous: i64,
    checkpoints: Vec<Checkpoint>,
    active: usize,
}

impl Profile {
    pub fn begin_frame(&mut self, now: i64) {
        self.previous = now;
    }

    #[cfg(test)]
    pub(crate) fn checkpoint_count(&self) -> usize {
        self.active
    }

    pub(crate) fn checkpoint(&mut self, tag: &str, now: i64) {
        let elapsed = now.saturating_sub(self.previous) as f64 / 1e9;
        self.previous = now;
        // A failed draw may produce a shorter report. Reuse the slots and
        // their strings, but only sample tags visited since the last dump.
        let index = self.checkpoints[..self.active]
            .iter()
            .position(|p| p.name == tag)
            .unwrap_or(self.active);
        if index == self.active {
            if index == self.checkpoints.len() {
                self.checkpoints.push(Checkpoint::default());
            }
            let point = &mut self.checkpoints[index];
            point.name.clear();
            point.name.push_str(tag);
            point.count = 0;
            point.total = 0.;
            point.peak = 0.;
            self.active += 1;
        }
        let point = &mut self.checkpoints[index];
        point.count += 1;
        point.total += elapsed;
        point.peak = point.peak.max(elapsed);
    }

    pub fn report(&mut self, name: &str) -> String {
        if self.active == 0 {
            return String::new();
        }
        // The desktop sorted the name-ordered map by decreasing total time.
        let points = &mut self.checkpoints[..std::mem::take(&mut self.active)];
        points.sort_unstable_by(|a, b| {
            b.total
                .total_cmp(&a.total)
                .then_with(|| a.name.cmp(&b.name))
        });
        let mut output = String::with_capacity(16 + name.len() + 32 * points.len());
        write!(output, "PROFILING {name}::: ").unwrap();
        for p in points {
            let average = p.total / p.count as f64;
            write!(output, "{}: (", p.name).unwrap();
            if p.count > 1 {
                write!(output, "Samples={}x", p.count).unwrap();
            }
            write!(output, "{:.2} ms average", average * 1000.0).unwrap();
            if p.peak > 2.0 * average {
                write!(output, " Peak={:.2} ms", p.peak * 1000.0).unwrap();
            }
            output.push_str("). ");
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorter_frames_do_not_replay_stale_tags_or_peaks() {
        let mut profile = Profile::default();
        for width in [3, 1, 0, 3] {
            profile.begin_frame(0);
            for (i, label) in ["draw", "swap", "events"]
                .into_iter()
                .take(width)
                .enumerate()
            {
                profile.checkpoint(label, (i as i64 + 1) * 1_000_000);
            }
            assert_eq!(profile.checkpoint_count(), width);
            let report = profile.report("mainloop");
            assert_eq!(report.matches("(1.00 ms average)").count(), width);
            assert_eq!(report.contains("swap:"), width == 3);
            assert_eq!(report.is_empty(), width == 0);
            assert_eq!(profile.checkpoint_count(), 0);
        }
    }

    #[test]
    fn report_preserves_ties_peaks_and_clock_across_dumps() {
        let mut profile = Profile::default();
        assert!(profile.report("mainloop").is_empty());
        profile.checkpoint("swap", 1_000_000);
        profile.checkpoint("draw", 2_000_000);
        profile.checkpoint("misc", 5_333_333);
        profile.checkpoint("draw", 5_333_333);
        profile.checkpoint("draw", 5_333_333);
        assert_eq!(
            profile.report("mainloop"),
            "PROFILING mainloop::: misc: (3.33 ms average). draw: (Samples=3x0.33 ms average Peak=1.00 ms). swap: (1.00 ms average). "
        );
        profile.checkpoint("events", 5_388_888);
        assert_eq!(
            profile.report("mainloop"),
            "PROFILING mainloop::: events: (0.06 ms average). "
        );
    }
}
