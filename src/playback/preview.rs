//! One beat timeline per preview. The audio callback never reads the UI's
//! selection or mutates a live chart. The UI drains completed batches.
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone)]
pub struct Preview {
    start: f64,
    state: Arc<Shared>,
}

struct Shared {
    ready: AtomicBool,
    batch: Mutex<State>,
}

struct State {
    has_beats: bool,
    pending: Vec<f64>,
}

pub fn preview_beats(start: f64, has_beats: bool) -> Preview {
    Preview {
        start: if start.is_finite() { start } else { 0.0 },
        state: Arc::new(Shared {
            ready: AtomicBool::new(false),
            batch: Mutex::new(State {
                has_beats,
                pending: Vec::new(),
            }),
        }),
    }
}

impl Preview {
    /// The browser only needs mutable access to the selected song when
    /// the analyzer actually has a batch to append.
    pub(crate) fn has_pending(&self) -> bool {
        self.state.ready.load(Ordering::Acquire)
    }

    pub fn publish(&self, detected: &[f64], first_period: f64) {
        let Some(&first) = detected.first() else {
            return;
        };
        let mut state = self.state.batch.lock().unwrap_or_else(|e| e.into_inner());
        if !state.has_beats && first_period > 0.0 {
            // Recover the beats before the first detection in chronological
            // order. Bound bad detector output to one beat per analysis hop.
            const MAX_HOPS: usize = super::stems::CAPACITY / (2 * super::tempo::HOP);
            let mut beat = first - first_period;
            while beat > 0.02 && beat - first_period < beat && state.pending.len() < MAX_HOPS {
                state.pending.push(beat + self.start);
                beat -= first_period;
            }
            state.pending.reverse();
        }
        state.pending.extend(
            detected
                .iter()
                .filter(|b| b.is_finite())
                .map(|b| b + self.start),
        );
        if !state.pending.is_empty() {
            state.has_beats = true;
            self.state.ready.store(true, Ordering::Release);
        }
    }

    pub fn take_beats(&self) -> Vec<f64> {
        // Never block a render while the analyzer is publishing results.
        match self.state.batch.try_lock() {
            Ok(mut state) => {
                // Both flag changes are made under the same lock, so a
                // racing publication cannot be cleared by a late reader.
                self.state.ready.store(false, Ordering::Release);
                std::mem::take(&mut state.pending)
            }
            Err(_) => Vec::new(),
        }
    }
}
