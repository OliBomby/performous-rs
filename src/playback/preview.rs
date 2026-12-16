//! One beat timeline per preview. The audio callback never reads the UI's
//! selection or mutates a live chart. The UI drains completed batches.
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Preview {
    start: f64,
    state: Arc<Mutex<State>>,
}

struct State {
    has_beats: bool,
    pending: Vec<f64>,
}

pub fn preview_beats(start: f64, has_beats: bool) -> Box<Preview> {
    Box::new(Preview {
        start: if start.is_finite() { start } else { 0.0 },
        state: Arc::new(Mutex::new(State {
            has_beats,
            pending: Vec::new(),
        })),
    })
}

impl Preview {
    pub fn publish(&self, detected: &[f64], first_period: f64) {
        let Some(&first) = detected.first() else {
            return;
        };
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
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
        state.has_beats |= !state.pending.is_empty();
    }

    pub fn take_beats(&self) -> Vec<f64> {
        // Never block a render while the analyzer is publishing results.
        match self.state.try_lock() {
            Ok(mut state) => std::mem::take(&mut state.pending),
            Err(_) => Vec::new(),
        }
    }
}
