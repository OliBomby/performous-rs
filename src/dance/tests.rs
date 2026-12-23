//! Drive the live dance session with presses at known song times.
use super::{Session, ordered_steps, points, session};
use crate::{
    charts::types::{Arrow, DanceTracks, Steps, Stop},
    input::{
        self,
        types::{Claim, DevType, Source, SourceType},
    },
    instrument::{
        Tracks, panel, participate, tracks,
        types::{BatchEnd, Panel, Participation},
    },
};

fn tap(panel: u32, time: f64) -> Arrow {
    Arrow {
        panel,
        begin: time,
        end: time,
        kind: b'1',
        phase: 0.,
    }
}
fn hold(panel: u32, begin: f64, end: f64) -> Arrow {
    Arrow {
        kind: b'2',
        end,
        ..tap(panel, begin)
    }
}
fn mine(panel: u32, time: f64) -> Arrow {
    Arrow {
        kind: b'M',
        ..tap(panel, time)
    }
}

#[test]
fn simultaneous_steps_keep_chart_order() {
    let chart = Steps {
        arrows: (0..40).map(|i| tap(i % 4, 1.)).collect(),
        ..Steps::default()
    };
    let panels = ordered_steps(&chart).into_iter().map(|s| s.panel);
    assert!(panels.eq((0..40).map(|i| i % 4)));
}

struct Player {
    session: Box<Session>,
    participant: Participation,
    device: Claim,
    menu: Panel,
    tracks: Box<Tracks>,
    stops: u32,
    big_streaks: Vec<i32>,
    penalty: bool,
}

impl Player {
    fn new(arrows: Vec<Arrow>) -> Self {
        Self::with_stops(arrows, Vec::new())
    }

    fn with_stops(arrows: Vec<Arrow>, stops: Vec<Stop>) -> Self {
        let mut session = session(&DanceTracks {
            tracks: vec![],
            stops,
        });
        let notes = Steps {
            arrows,
            ..Steps::default()
        };
        session.select_steps("dance-single", 0, ordered_steps(&notes));
        let device = DevType::DancePad;
        let mut menu = panel();
        menu.nav.open = false;
        Self {
            session,
            menu,
            device: Claim {
                source: Source {
                    kind: SourceType::None,
                    device: 0,
                    channel: 0,
                },
                device,
                events: input::queue(),
            },
            participant: participate(-1.),
            tracks: tracks(device),
            stops: 0,
            big_streaks: vec![],
            penalty: true,
        }
    }

    fn frame(&mut self, time: f64) -> f64 {
        self.run(time, None)
    }
    fn press(&mut self, time: f64, panel: u32, down: bool) {
        self.run(time, Some((panel, down)));
    }

    fn run(&mut self, time: f64, event: Option<(u32, bool)>) -> f64 {
        let state = self
            .session
            .start_frame(time, self.penalty, &mut self.participant);
        if state.stopped {
            self.stops += 1;
        }
        if let Some((button, down)) = event {
            let mut event = self.device.source.raw(0, f64::from(down), 0);
            event.device = self.device.device;
            event.button = button;
            self.device.events.push(event);
        }
        let batch = self.session.events(
            &mut self.device,
            &mut self.participant,
            &mut self.menu,
            &self.tracks,
        );
        assert_eq!(batch.end, BatchEnd::Drained);
        let streak = self.session.end_frame(false, &mut self.participant);
        if streak != 0 {
            self.big_streaks.push(streak);
        }
        state.time
    }
    fn step(&mut self, time: f64, panel: u32) {
        self.press(time, panel, true);
        self.press(time + 0.01, panel, false);
    }
}

#[test]
fn countdown_targets_the_opening_hold_even_when_a_later_tap_ends_first() {
    let mut p = Player::new(vec![hold(0, 1., 8.), tap(1, 5.)]);
    let first = p.session.notes_begin();
    assert_eq!(first, 1.);
    for (time, cue) in [
        (-3., "- 3 -"),
        (-2., "- 2 -"),
        (-1., "- 1 -"),
        (0., "Rock On!"),
    ] {
        assert_eq!(p.participant.count(time, first), cue);
    }

    p.session.select_steps("dance-single", 1, Vec::new());
    assert!(p.session.notes_begin().is_infinite());
}

#[test]
fn points_depend_on_the_timing_error() {
    assert_eq!(points(0.0), 50);
    assert_eq!(points(0.014), 50);
    assert_eq!(points(-0.025), 40);
    assert_eq!(points(0.04), 30);
    assert_eq!(points(0.05), 20);
    assert_eq!(points(0.07), 15);
    assert_eq!(points(-0.1), 10);
    assert_eq!(points(0.14), 5);
}

#[test]
fn scores_a_hit_when_the_note_has_passed() {
    let mut p = Player::new(vec![tap(0, 1.0), tap(1, 2.0)]);
    p.step(1.0, 0);
    assert_eq!(p.session.game().score().streak, 1);
    assert_eq!(p.session.game().score().points, 0.0); // The note is still in its window
    p.frame(1.2);
    assert_eq!(p.session.game().score().points, 50.0);
    assert_eq!(p.participant.passed, 1);
    assert_eq!(p.session.game().factor(), 10000.0 / 100.0);
}

#[test]
fn presses_outside_the_window_or_on_the_wrong_panel_do_not_hit() {
    let mut p = Player::new(vec![tap(0, 1.0)]);
    p.step(0.8, 0); // Too early
    p.step(0.95, 1); // Wrong panel
    assert_eq!(p.session.game().score().streak, 0);
    p.step(1.1, 0); // Late but in the window
    p.frame(1.5);
    assert_eq!(p.session.game().score().points, 10.0);
    assert_eq!(p.session.game().score().streak, 1);
}

#[test]
fn a_press_in_the_frame_in_which_a_note_leaves_its_window_still_hits() {
    let mut p = Player::new(vec![tap(0, 1.0), tap(1, 1.3)]);
    p.frame(0.9);
    // At 1.2 the first note (missed) leaves its window, and the second one is 100 ms ahead
    p.press(1.2, 1, true);
    assert_eq!(p.session.game().score().streak, 1);
    p.frame(1.5);
    assert_eq!(p.session.game().score().points, 10.0);
}

#[test]
fn a_press_hits_the_closest_note_in_its_window() {
    let mut p = Player::new(vec![tap(0, 1.0), tap(0, 1.1)]);
    p.step(1.09, 0); // 90 ms after the first note, 10 ms before the second one
    p.frame(1.5);
    assert!(!p.session.game().steps()[0].hit);
    assert!(p.session.game().steps()[1].hit);
    assert_eq!(p.session.game().score().points, 50.0);
}

#[test]
fn a_miss_ends_the_streak() {
    let mut p = Player::new(vec![tap(0, 1.0), tap(1, 1.5), tap(2, 2.0)]);
    p.step(1.0, 0);
    p.step(1.5, 1);
    assert_eq!(p.session.game().score().streak, 2);
    p.frame(2.5);
    assert_eq!(p.session.game().score().streak, 0);
    assert_eq!(p.session.game().score().longest, 2);
    assert_eq!(p.session.game().score().points, 100.0);
}

#[test]
fn a_hold_scores_when_held_to_the_end() {
    let mut p = Player::new(vec![hold(0, 1.0, 2.0)]);
    p.press(1.0, 0, true);
    p.frame(1.5);
    p.press(2.0, 0, false);
    p.frame(2.3);
    assert_eq!(p.session.game().score().points, 50.0);
    assert!(p.session.game().steps()[0].released);
}

#[test]
fn releasing_a_hold_early_scores_nothing() {
    let mut p = Player::new(vec![hold(0, 1.0, 2.0)]);
    p.press(1.0, 0, true);
    p.press(1.5, 0, false);
    assert_eq!(p.session.game().score().streak, 0);
    p.frame(2.3);
    assert_eq!(p.session.game().score().points, 0.0);
    assert_eq!(p.session.game().steps()[0].release_time, 1.5);
}

#[test]
fn a_hold_released_within_the_tolerance_of_its_end_still_scores() {
    let mut p = Player::new(vec![hold(0, 1.0, 2.0)]);
    p.press(1.0, 0, true);
    p.press(1.9, 0, false); // 100 ms early, within maxTolerance (150 ms)
    assert_eq!(p.session.game().score().streak, 1);
    p.frame(2.3);
    assert_eq!(p.session.game().score().points, 50.0);
}

#[test]
fn avoiding_mines_allows_a_perfect_score() {
    for count in [9, 97] {
        let mut notes: Vec<_> = (1..=count).map(|i| tap(0, f64::from(i))).collect();
        notes.push(mine(1, 1.5));
        let mut p = Player::new(notes);
        for i in 1..=count {
            p.step(f64::from(i), 0);
        }
        p.frame(f64::from(count) + 1.);
        assert_eq!(p.session.displayed_score(), 10_000);
    }
}

#[test]
fn avoiding_mines_does_not_count_as_inactivity() {
    let mines = (1..=20).map(|i| mine(0, f64::from(i))).collect();
    let mut p = Player::new(mines);
    for i in 1..=20 {
        p.frame(f64::from(i) + 0.2);
    }
    assert!(!p.participant.dead());
    assert_eq!(p.participant.passed, 0);
    assert_eq!(p.session.displayed_score(), 0);
    assert!(p.session.game().factor().is_finite());

    let taps = (1..=20).map(|i| tap(0, f64::from(i))).collect();
    let mut p = Player::new(taps);
    p.frame(21.);
    assert!(p.participant.dead());
}

#[test]
fn stepping_on_a_mine_costs_points_with_the_miss_penalty() {
    let mut p = Player::new(vec![tap(0, 1.0), mine(1, 1.5)]);
    p.step(1.0, 0);
    p.step(1.5, 1);
    assert_eq!(p.session.game().score().streak, 0);
    p.frame(2.0);
    assert_eq!(p.session.game().score().points, 0.0); // 50 for the tap, -50 for the mine
}

#[test]
fn standing_on_a_panel_when_its_mine_comes_costs_points() {
    let mut p = Player::new(vec![mine(1, 1.5)]);
    p.press(1.0, 1, true);
    p.frame(1.45);
    assert_eq!(p.session.game().score().points, -50.0);
    p.frame(1.5);
    assert_eq!(p.session.game().score().points, -50.0); // Once
}

#[test]
fn standing_on_a_mine_matches_a_fresh_press_even_beside_a_hold_tail() {
    for end in [2., 3.] {
        for standing in [true, false] {
            for penalty in [true, false] {
                let mut p = Player::new(vec![hold(0, 1., end), mine(1, 3.)]);
                p.penalty = penalty;
                p.press(1., 0, true);
                p.press(if standing { 2.5 } else { 3. }, 1, true);
                p.frame(3.);
                p.frame(3.2);
                let game = p.session.game();
                assert!(game.steps()[1].hit, "end {end}, standing {standing}");
                assert_eq!(game.score().points, if penalty { 0. } else { 50. });
                assert_eq!(game.score().streak, 0, "end {end}, standing {standing}");
            }
        }
    }
}

#[test]
fn mines_cost_nothing_without_the_miss_penalty() {
    let mut p = Player::new(vec![mine(1, 1.5)]);
    p.penalty = false;
    p.step(1.5, 1);
    p.frame(2.0);
    assert_eq!(p.session.game().score().points, 0.0);
}

#[test]
fn the_chart_stands_still_during_a_stop() {
    let mut p = Player::with_stops(
        vec![tap(0, 3.0)],
        vec![Stop {
            begin: 1.,
            duration: 2.,
        }],
    );
    assert_eq!(p.frame(0.5), 0.5);
    assert_eq!(p.frame(1.5), 1.0);
    assert_eq!(p.frame(2.9), 1.0);
    assert_eq!(p.stops, 1);
    assert_eq!(p.frame(3.5), 1.5);
    assert_eq!(p.frame(5.0), 3.0); // The note, 2 s late in song time
    p.step(5.0, 0);
    p.frame(6.0);
    assert_eq!(p.session.game().score().points, 50.0);
}

#[test]
fn reports_every_tenth_streak() {
    let notes = (0..21)
        .map(|i| tap(i % 4, 1. + 0.5 * f64::from(i)))
        .collect();
    let mut p = Player::new(notes);
    for i in 0..21 {
        p.step(1. + 0.5 * f64::from(i), i % 4);
    }
    assert_eq!(p.big_streaks, [10, 20]);
}

#[test]
fn ten_steps_after_a_miss_earn_another_celebration() {
    let mut p = Player::new((1..=21).map(|i| tap(0, f64::from(i))).collect());
    for i in 1..=21 {
        if i == 11 {
            p.frame(11.5);
        } else {
            p.step(f64::from(i), 0);
        }
    }
    assert_eq!(p.big_streaks, [10, 10]);
    assert_eq!(p.session.game().score().longest, 10);
}

#[test]
fn reset_score_forgets_score_and_streaks() {
    let mut p = Player::new(vec![tap(0, 1.0), tap(0, 2.0)]);
    p.step(1.0, 0);
    p.frame(1.5);
    p.session.rejoin();
    assert_eq!(p.session.game().score().points, 0.0);
    assert_eq!(p.session.game().score().streak, 0);
    assert_eq!(p.session.game().score().longest, 0);
    p.step(2.0, 0);
    p.frame(2.5);
    assert_eq!(p.session.game().score().points, 50.0);
}

#[test]
fn queued_press_during_a_stop_hits_before_the_frame_expires_the_step() {
    let mut p = Player::with_stops(
        vec![tap(0, 1.), tap(0, 1.2)],
        vec![Stop {
            begin: 1.,
            duration: 0.5,
        }],
    );
    crate::animation::WALL.set(10_000_000_000);
    let mut event = p.device.source.raw(0, 1., 9_600_000_000);
    event.device = p.device.device;
    event.button = 0;
    p.device.events.push(event);
    p.frame(1.7);
    assert!(p.session.game().steps()[0].hit);
    assert!(!p.session.game().steps()[1].hit);
    assert_eq!(p.session.game().score().points, 50.);
}
