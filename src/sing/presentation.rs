//! Singing setup, player-to-track assignment and stage presentation.
use super::{Loading, Stage, types::*};
use crate::animation::Animation;
use crate::graph::types::SingerPosition;

pub fn setup_delay(controllers: bool) -> f64 {
    if controllers { -5.0 } else { -1.0 }
}

pub fn voice_menu(players: usize, tracks: usize, duet: bool) -> VoiceMenu {
    let count = if duet { players.max(1) } else { 1 };
    VoiceMenu {
        choose_mode: players > 1,
        start: tracks <= 1,
        defaults: (0..count)
            .map(|index| match (tracks, duet, index % 2) {
                (0..=1, _, _) => Voice::Default,
                (_, false, _) => Voice::Together,
                (_, true, 0) => Voice::Lead,
                _ => Voice::Second,
            })
            .collect(),
    }
}

pub fn voices(choices: &[u16], duet: bool, tracks: usize) -> Voices {
    let mut result = Voices::default();
    if tracks == 0 {
        return result;
    }
    // With no microphones the lyrics still use one display track. Each mic
    // scores independently even when several share a single lyric line.
    let first = choices.first().copied().unwrap_or_default();
    for &choice in if choices.is_empty() {
        std::slice::from_ref(&first)
    } else {
        choices
    } {
        let selection = if duet { choice } else { first };
        result.selected.push(selection);
        if !result.visible.contains(&selection) {
            result.visible.push(selection);
        }
    }
    result.combined = tracks > 1 && result.visible.len() > 1;
    result
}

pub fn singer_position(index: usize, count: usize, instruments: bool) -> SingerPosition {
    if !instruments && count <= 1 {
        SingerPosition::Full
    } else if index == 0 {
        SingerPosition::Top
    } else {
        SingerPosition::Bottom
    }
}

const MIN_ASPECT: f32 = 1.33;
const MAX_ASPECT: f32 = 2.35;

pub fn backdrop(image: bool, aspect: f32, video: bool) -> Backdrop {
    let aspect = if image { aspect } else { MAX_ASPECT };
    Backdrop {
        aspect,
        fill: aspect > MAX_ASPECT || (video && aspect > MIN_ASPECT),
        fill_aspect: MIN_ASPECT,
    }
}

impl Backdrop {
    pub fn border(&self, video_aspect: f32) -> f32 {
        // Video dimensions become available only after rendering the frame.
        let aspect = if video_aspect > 0.0 {
            video_aspect
        } else {
            self.aspect
        };
        0.5 / aspect.clamp(MIN_ASPECT, MAX_ASPECT) + 0.2
    }
}

pub(super) struct Timers {
    results: Animation,
    status: Animation,
    duet: Animation,
}

impl Default for Timers {
    fn default() -> Self {
        Self {
            results: Animation::new(0.0, 1.0),
            status: Animation::new(0.0, 1.0),
            duet: Animation::new(0.0, 1.0),
        }
    }
}

impl Stage {
    pub fn start(&mut self) {
        self.frame_settings.take();
        self.loading = Some(Loading::Camera);
        self.interacted = false;
        self.timers.duet.value.set(10.0);
    }

    pub fn interact(&mut self) {
        self.interacted = true;
    }

    pub fn start_default(&self) -> bool {
        !self.interacted && self.timers.duet.get() == 0.0
    }

    pub fn arm_results(&mut self, seconds: u32) {
        self.timers.results.value.set(f64::from(seconds));
    }

    pub fn results_expired(&self) -> bool {
        self.timers.results.get() == 0.0
    }

    pub fn prompt(
        &mut self,
        phase: Phase,
        karaoke: bool,
        autoplay: bool,
        microphones: bool,
    ) -> Prompt {
        let caption = self.caption(
            phase,
            karaoke,
            autoplay,
            microphones,
            self.timers.status.get() == 0.0,
        );
        if caption.restart_timer {
            self.timers.status.value.set(1.0);
        }
        caption.prompt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;

    #[test]
    fn countdowns_survive_screen_changes_and_stop_on_input() {
        WALL.set(0);
        let mut stage = Stage::default();
        stage.start();
        for second in 1..=10 {
            WALL.set(second * 1_000_000_000);
            assert_eq!(stage.start_default(), second == 10);
        }
        stage.interact();
        assert!(!stage.start_default());
        stage.arm_results(2);
        // An animation advances at most one second per read.
        assert!(!stage.results_expired());
        WALL.set(11_000_000_000);
        assert!(stage.results_expired());
        assert_eq!(
            stage.prompt(Phase::Finished, false, true, false),
            Prompt::Prepare
        );
        stage.reset();
        stage.start();
        assert_eq!(
            stage.prompt(Phase::Finished, false, true, false),
            Prompt::Autoplay
        );
    }
}
