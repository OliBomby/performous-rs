//! Guitar, bass and drum frame sequencing. Held frets and menu flashes
//! are updated even when the menu consumes the event before scoring.
mod neck;
#[cfg(test)]
mod tests;
pub use neck::{Neck, neck};

use super::{
    InputClock, Overlay, Tracks, displayed_score,
    types::{BatchEnd, Claim, Counter, Dispatch, EventBatch, Hint, Panel, Participation, Route},
};
use crate::guitar::{
    Effect, Effects, Guitar, Mode,
    types::{Part, Settings},
};
use crate::logging::{
    record,
    types::{Level, System},
};
use crate::recording::{Recorder, recorder};
use crate::sing::types::BandFrame;

/// Sample pause, sound and translation state at the event that needs it.
/// A miss with a specific pad must leave the shared random sequence alone.
pub(super) trait Feedback {
    fn paused(&self) -> bool;
    fn random_index(&self) -> u32;
    fn sample(&self, name: &str);
    fn message(&self, key: &str) -> std::io::Result<String>;
}

impl Feedback for BandFrame<'_> {
    fn paused(&self) -> bool {
        self.output.paused()
    }
    fn random_index(&self) -> u32 {
        crate::platform::random::index() as u32
    }
    fn sample(&self, name: &str) {
        self.output.trigger(name.into());
    }
    fn message(&self, key: &str) -> std::io::Result<String> {
        self.painter.translate(key)
    }
}

pub struct BandSession {
    game: Guitar,
    effects: Effects,
    recorder: Recorder,
    counters: [Counter; 2],
    buffers: neck::Buffers,
    clock: InputClock,
    settings: Settings,
    bend: f64,
}

pub fn band_session(mode: Mode) -> Box<BandSession> {
    Box::new(BandSession {
        game: Guitar::new(mode),
        effects: Effects::default(),
        recorder: recorder(),
        counters: Default::default(),
        buffers: neck::Buffers::default(),
        clock: InputClock::default(),
        settings: Settings::default(),
        bend: 0.,
    })
}

impl BandSession {
    pub fn select_part(&mut self, part: &Part, level: u32) -> bool {
        if !part.supports(level) {
            return false;
        }
        let selected = self.game.select(&part.frets, level);
        // A supported but unusable track rebuilds the previous difficulty.
        self.effects.reset_hits(self.game.chords().len());
        if selected {
            self.recorder.chart(&part.name, level);
        }
        selected
    }

    pub(super) fn mix(&self) -> (f64, f64) {
        (self.game.correctness(), self.bend)
    }

    pub fn game(&self) -> &Guitar {
        &self.game
    }

    pub fn effects(&mut self) -> &mut Effects {
        &mut self.effects
    }

    pub fn report(&self) -> &Recorder {
        &self.recorder
    }

    pub fn start_frame(&mut self, time: f64, settings: Settings) -> f64 {
        self.clock = InputClock::new(time);
        self.recorder.frame(time);
        self.settings = settings;
        self.game.begin_frame(time);
        self.game
            .chords()
            .first()
            .map_or(f64::INFINITY, |c| c.begin)
    }

    /// Return to the graph for a menu adjustment that could replace this
    /// session. Miss samples and whammy share the platform RNG, so play
    /// sounds before reading the next input.
    pub(super) fn events(
        &mut self,
        device: &mut Claim,
        player: &mut Participation,
        menu: &mut Panel,
        tracks: &Tracks,
        overlay: &mut Overlay,
        signals: &impl Feedback,
    ) -> std::io::Result<EventBatch> {
        while let Some((route, value, time)) = player.next_input(device, menu, &self.clock) {
            self.buttons(&route, value);
            if let Some(adjust) = menu.process_menu(&route, tracks) {
                return Ok(adjust);
            }
            if route.dispatch == Dispatch::Reopen {
                return Ok(EventBatch::done(BatchEnd::Reopen));
            }
            if route.dispatch != Dispatch::Play || signals.paused() {
                continue;
            }

            let drums = self.game.drums();
            let noise = if !drums && route.button == crate::input::GUITAR_WHAMMY {
                crate::platform::random::draw().unit()
            } else {
                0.
            };
            let layer = route.button >> 8;
            let fret = route.button & 255;
            if drums && value != 0. && layer < 8 && fret < 5 {
                let time = crate::number::Decimal(time);
                record(
                    System::INSTRUMENTS,
                    Level::Debug,
                    format!("DrumHit={time}, Layer={layer}, Fret={fret}.").as_bytes(),
                );
            }
            if self.play_at(time, route.button, value, noise, player) {
                self.notify(overlay, signals)?;
            }
        }
        Ok(EventBatch::done(BatchEnd::Drained))
    }

    pub fn buttons(&mut self, route: &Route, value: f64) {
        // The scoring impulse includes noise and lasts one frame. Audio
        // follows the physical control, including releases during a pause.
        if route.button == crate::input::GUITAR_WHAMMY {
            self.bend = value.clamp(0., 1.);
        }
        if route.hold {
            self.game.set_pressed(route.panel, value != 0.);
            self.recorder
                .pressed(route.panel, self.game.pressed(route.panel));
        }
        if route.flash {
            self.effects.flash_button(route.panel);
        }
    }

    pub fn play(
        &mut self,
        button: u32,
        value: f64,
        noise: f64,
        player: &mut Participation,
    ) -> bool {
        self.play_at(self.clock.song, button, value, noise, player)
    }

    fn play_at(
        &mut self,
        time: f64,
        button: u32,
        value: f64,
        noise: f64,
        player: &mut Participation,
    ) -> bool {
        // The recorder keeps drum releases even though only strikes reach
        // the scoring engine. A release must never replay the previous hit.
        self.game.input(time, button, value, noise, self.settings);
        self.recorder
            .input_at(time, button, value, self.game.state().whammy);
        self.feedback(player)
    }

    pub fn end_frame(&mut self, player: &mut Participation) -> bool {
        if !self.game.drums() {
            self.effects.hold_buttons(&self.game);
        }
        self.game.update(self.clock.song, self.settings);
        let score = self.game.state();
        self.recorder
            .state(score.score, score.streak, score.longest, score.meter);
        self.feedback(player)
    }

    pub(super) fn finish(
        &mut self,
        player: &mut Participation,
        overlay: &mut Overlay,
        signals: &impl Feedback,
    ) -> std::io::Result<()> {
        if self.end_frame(player) {
            self.notify(overlay, signals)?;
        }
        Ok(())
    }

    /// Update the local animations first. The session only needs a
    /// second pass when the input also triggered sound or a popup.
    fn feedback(&mut self, player: &mut Participation) -> bool {
        let mut pending = false;
        for &event in self.game.notifications() {
            match event {
                Effect::Flame(fret) => self.effects.ignite(fret),
                Effect::Kick => self.effects.kick(),
                Effect::ErrorMeter(error) => self.effects.timing(f64::from(error)),
                Effect::Passed(time) => player.note_passed(time),
                Effect::Miss(_) | Effect::Power | Effect::SoloEnded(_) | Effect::Streak(_) => {
                    pending = true
                }
            }
        }
        pending
    }

    fn notify(&self, overlay: &mut Overlay, signals: &impl Feedback) -> std::io::Result<()> {
        for &event in self.game.notifications() {
            match event {
                Effect::Miss(fret) => {
                    signals.sample(miss_audio(self.game.drums(), fret, || {
                        signals.random_index()
                    }));
                }
                Effect::Power => overlay.power(
                    signals.message("God Mode\nActivated!")?,
                    signals.message("Mistakes ignored!")?,
                ),
                Effect::SoloEnded(percent) => overlay.solo(percent),
                Effect::Streak(count) => overlay.streak(count, &signals.message("Streak!")?),
                // The local effects have already been applied.
                Effect::Flame(_) | Effect::Kick | Effect::ErrorMeter(_) | Effect::Passed(_) => {}
            }
        }
        Ok(())
    }

    pub fn rejoin(&mut self) {
        self.bend = 0.;
        self.game.reset_score();
        self.recorder.rejoin();
    }

    pub fn displayed_score(&self) -> u32 {
        let score = self.game.state();
        displayed_score(score.score, score.factor)
    }

    pub fn record_draw(&mut self, time: f64) {
        self.recorder.draw(time);
    }

    pub fn counters(&mut self, width: f32) -> &[Counter] {
        let state = self.game.state();
        let value = self.displayed_score();
        let [score, streak] = &mut self.counters;
        let x = -0.53 * width;
        let height = 0.15 * width;
        score.set(
            format_args!("{value:04}"),
            x,
            -0.22,
            height,
            [0.1, 0.3, 1., 0.9],
        );
        streak.set(
            format_args!("{}/{}", state.streak as u32, state.longest as u32),
            x,
            -0.18,
            height * 0.75,
            [0.6, 0.6, 0.7, 0.95],
        );
        &self.counters
    }

    pub fn hint(&self, time: f64) -> Hint<'static> {
        let hint = |label, x| Hint {
            label,
            x,
            alpha: (((time % 1.) - 0.5).abs() * 2.) as f32,
        };
        if self.game.can_activate() {
            if !self.game.drums() {
                return hint("God Mode Ready!", -0.12);
            }
            if self
                .game
                .fill_span()
                .is_some_and(|s| time >= s.begin && time <= s.end)
            {
                return hint("Drum Fill!", -0.12);
            }
        } else if self.game.state().solo {
            return hint("Solo!", -0.03);
        }
        hint("", 0.)
    }
}

fn miss_audio(drums: bool, fret: Option<u32>, random: impl FnOnce() -> u32) -> &'static str {
    super::miss_sample(drums, fret.unwrap_or_else(random))
}

#[test]
fn only_pick_misses_consume_the_shared_random_sequence() {
    let mut random = [11, 6].into_iter();
    let mut pick = || random.next().unwrap();
    assert_eq!(miss_audio(true, Some(2), &mut pick), "drum hi-hat");
    assert_eq!(miss_audio(false, None, &mut pick), "guitar fail6");
    assert_eq!(miss_audio(false, None, pick), "guitar fail1");
}
