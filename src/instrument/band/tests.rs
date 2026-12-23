//! Drive real guitar and drum sessions with timestamped controller input.
use super::{BandSession, Feedback, band_session};
use crate::{
    animation::WALL,
    guitar::types::{Part, Settings, Span},
    input::{
        self, DRUMS_GREEN, DRUMS_KICK, DRUMS_RED, DRUMS_YELLOW, GUITAR_GREEN, GUITAR_PICK_DOWN,
        GUITAR_RED, GUITAR_YELLOW,
        types::{Claim, DevType, Source, SourceType},
    },
    instrument::{
        Overlay, Tracks, overlay, panel, participate, tracks,
        types::{BatchEnd, Panel, Participation},
    },
};
use std::cell::{Cell, RefCell};

const EXPERT: u32 = 4;
const HARD: u32 = 3;
const KIDS: u32 = 0;

fn make_track(notes: &[(u32, f64, f64)]) -> Part {
    let mut track = Part {
        name: "guitar".into(),
        ..Part::default()
    };
    for &(fret, begin, end) in notes {
        track.lane_mut(0x60 + fret).notes.push(Span { begin, end });
    }
    track
}

#[derive(Default)]
struct Sounds {
    paused: Cell<bool>,
    misses: RefCell<Vec<String>>,
    random_calls: Cell<u32>,
}

impl Feedback for Sounds {
    fn paused(&self) -> bool {
        self.paused.get()
    }
    fn random_index(&self) -> u32 {
        self.random_calls.set(self.random_calls.get() + 1);
        11
    }
    fn sample(&self, name: &str) {
        self.misses.borrow_mut().push(name.into());
    }
    fn message(&self, key: &str) -> std::io::Result<String> {
        Ok(key.into())
    }
}

struct Player {
    session: Box<BandSession>,
    participant: Participation,
    sounds: Sounds,
    device: Claim,
    menu: Panel,
    tracks: Box<Tracks>,
    overlay: Box<Overlay>,
    last: f64,
}

impl Player {
    fn new(track: &Part, drums: bool, level: u32) -> Self {
        WALL.set(0);
        let mut session = band_session(crate::guitar::Mode {
            drums,
            ..Default::default()
        });
        assert!(session.select_part(track, level));
        let device = if drums {
            DevType::Drums
        } else {
            DevType::Guitar
        };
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
            overlay: overlay(),
            sounds: Sounds::default(),
            last: 0.,
        }
    }

    fn frame(&mut self, time: f64, events: &[(u32, f64)]) {
        WALL.set(WALL.get() + ((time - self.last).max(0.) * 1e9) as i64);
        self.last = time;
        self.session.start_frame(
            time,
            Settings {
                miss_penalty: true,
                ..Settings::default()
            },
        );
        for &(button, value) in events {
            let mut event = self.device.source.raw(0, value, 0);
            event.device = self.device.device;
            event.button = button;
            self.device.events.push(event);
        }
        let batch = self
            .session
            .events(
                &mut self.device,
                &mut self.participant,
                &mut self.menu,
                &self.tracks,
                &mut self.overlay,
                &self.sounds,
            )
            .unwrap();
        let expected = if self.menu.nav.open && !events.is_empty() {
            BatchEnd::Adjust
        } else {
            BatchEnd::Drained
        };
        assert_eq!(batch.end, expected);
        self.session
            .finish(&mut self.participant, &mut self.overlay, &self.sounds)
            .unwrap();
    }
    fn press(&mut self, time: f64, button: u32) {
        self.frame(time, &[(button, 1.)]);
    }
    fn release(&mut self, time: f64, button: u32) {
        self.frame(time, &[(button, 0.)]);
    }
    fn pick(&mut self, time: f64) {
        self.frame(time, &[(GUITAR_PICK_DOWN, 1.), (GUITAR_PICK_DOWN, 0.)]);
    }
}

#[test]
fn releasing_a_fret_while_paused_stops_sustain_credit() {
    let track = make_track(&[(0, 1., 3.), (1, 4., 4.)]);
    for own_menu in [false, true] {
        let mut p = Player::new(&track, false, EXPERT);
        p.press(0.9, GUITAR_GREEN);
        p.pick(1.);
        p.frame(1.5, &[]);
        p.sounds.paused.set(true);
        p.menu.nav.open = own_menu;
        p.release(1.5, GUITAR_GREEN);
        p.menu.nav.open = false;
        p.sounds.paused.set(false);
        p.frame(3.1, &[]);
        assert_eq!(p.session.game().state().score, 75.);
    }
}

#[test]
fn whammy_audio_follows_the_held_control_until_release() {
    let track = make_track(&[(0, 1., 2.), (1, 3., 3.)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.frame(1., &[(input::GUITAR_WHAMMY, 0.75)]);
    assert_eq!(p.session.game().state().whammy, 0.75);
    p.frame(1.1, &[]);
    assert_eq!(p.session.game().state().whammy, 0.);
    assert_eq!(p.session.mix().1, 0.75);
    p.release(1.2, input::GUITAR_WHAMMY);
    assert_eq!(p.session.game().state().whammy, 0.);
    assert_eq!(p.session.mix().1, 0.);
}

#[test]
fn builds_chords_from_simultaneous_notes() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 1.0, 1.0), (2, 2.0, 2.0)]);
    let p = Player::new(&track, false, EXPERT);
    let chords = p.session.game().chords();
    assert_eq!(chords.len(), 2);
    assert_eq!(chords[0].polyphony, 2);
    assert!(chords[0].fret[0] && chords[0].fret[1]);
    assert_eq!(chords[1].polyphony, 1);
    assert_eq!(p.session.game().chords()[0].begin, 1.0);
}

#[test]
fn unavailable_difficulty_is_rejected() {
    let track = make_track(&[(0, 1.0, 1.0), (0, 2.0, 2.0)]);
    assert!(track.supports(EXPERT));
    assert!(!track.supports(HARD));
}

#[test]
fn pick_on_time_scores_full_points() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_GREEN);
    p.pick(1.0);
    assert_eq!(p.session.game().state().streak, 1);
    assert_eq!(p.session.game().state().score, 50.0);
    assert_eq!(p.session.game().chords()[0].status, 2); // picked
    assert!(p.sounds.misses.borrow().is_empty());
}

#[test]
fn late_pick_scores_less() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_GREEN);
    p.pick(1.08); // 80 ms late
    assert_eq!(p.session.game().state().score, 30.0);
}

#[test]
fn chord_scores_per_note() {
    let track = make_track(&[(0, 1.0, 1.0), (2, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.frame(0.9, &[(GUITAR_GREEN, 1.0), (GUITAR_YELLOW, 1.0)]);
    p.pick(1.0);
    assert_eq!(p.session.game().state().score, 100.0);
}

#[test]
fn pick_with_wrong_fret_is_a_miss() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_RED);
    p.pick(1.0);
    assert_eq!(p.session.game().state().streak, 0);
    assert_eq!(p.sounds.misses.borrow().len(), 1);
    assert_eq!(p.sounds.random_calls.get(), 1);
    assert_eq!(p.sounds.misses.borrow()[0], "guitar fail6");
    assert_eq!(p.session.game().state().score, 0.0); // The miss penalty never makes the score negative
}

#[test]
fn unplayed_chord_is_passed_and_breaks_the_streak() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 2.0), (2, 3.0, 3.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_GREEN);
    p.pick(1.0);
    assert_eq!(p.session.game().state().streak, 1);
    p.frame(2.0 + 0.15 + 0.01, &[]);
    assert_eq!(p.session.game().state().streak, 0);
    assert_eq!(p.participant.passed, 2); // The first chord (played) and the second one (missed)
}

#[test]
fn picking_past_a_missed_chord_breaks_the_streak_even_in_overlapping_windows() {
    for last in [2.1, 2.4] {
        let track = make_track(&[(0, 1., 1.), (0, 2., 2.), (0, last, last)]);
        let mut p = Player::new(&track, false, EXPERT);
        p.press(0.9, GUITAR_GREEN);
        p.pick(1.);
        p.pick(last);
        let state = p.session.game().state();
        assert_eq!(state.score, 100.);
        assert_eq!((state.streak, state.longest), (1, 1), "last {last}");
    }
}

#[test]
fn solo_counts_fast_chords_and_reports_once_without_a_following_note() {
    for second in [1.1, 1.4] {
        let mut track = make_track(&[(0, 1., 1.), (0, second, second), (0, 2., 2.)]);
        track.lane_mut(103).notes.push(Span {
            begin: 0.5,
            end: 7.,
        });
        let mut p = Player::new(&track, false, EXPERT);
        p.press(0.9, GUITAR_GREEN);
        p.pick(1.);
        p.pick(second);
        p.frame(2.2, &[]);
        p.frame(7.2, &[]);
        assert!(
            matches!(
                p.session.game().notifications(),
                [crate::guitar::Effect::SoloEnded(66)]
            ),
            "second chord at {second}"
        );
        p.frame(8., &[]);
        assert!(p.session.game().notifications().is_empty());
    }
}

#[test]
fn lower_frets_may_be_held_for_single_notes() {
    // A single note allows the player to hold lower frets.
    let track = make_track(&[(2, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.frame(0.9, &[(GUITAR_GREEN, 1.0), (GUITAR_YELLOW, 1.0)]);
    p.pick(1.0);
    assert_eq!(p.session.game().state().streak, 1);
}

#[test]
fn hammer_on_hits_tappable_note() {
    // Red follows green quickly, so it is tappable
    let track = make_track(&[(0, 1.0, 1.0), (1, 1.1, 1.1), (2, 3.0, 3.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    assert!(p.session.game().chords()[1].tappable);
    p.press(0.9, GUITAR_GREEN);
    p.pick(1.0);
    p.press(1.1, GUITAR_RED); // Hammer-on without picking
    assert_eq!(p.session.game().state().streak, 2);
    assert_eq!(p.session.game().chords()[1].status, 1); // tapped
}

#[test]
fn pull_off_hits_tappable_note() {
    // Releasing red while holding green plays the green note.
    let track = make_track(&[(1, 1.0, 1.0), (0, 1.1, 1.1), (2, 3.0, 3.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    assert!(p.session.game().chords()[1].tappable);
    p.frame(0.9, &[(GUITAR_GREEN, 1.0), (GUITAR_RED, 1.0)]);
    p.pick(1.0);
    assert_eq!(p.session.game().state().streak, 1);
    p.release(1.1, GUITAR_RED);
    assert_eq!(p.session.game().state().streak, 2);
    assert_eq!(p.session.game().chords()[1].status, 1);
}

#[test]
fn no_hammer_on_after_a_miss() {
    // After a miss, correctness drops to the miss volume (0 here), which disables tapping
    let track = make_track(&[(0, 1.0, 1.0), (1, 1.1, 1.1), (2, 3.0, 3.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_YELLOW);
    p.pick(1.0); // miss
    p.release(1.05, GUITAR_YELLOW);
    p.press(1.1, GUITAR_RED);
    assert_eq!(p.session.game().state().streak, 0);
    assert_eq!(p.session.game().chords()[1].status, 0);
}

#[test]
fn an_early_pick_earns_full_credit_from_the_start_of_the_sustain() {
    let track = make_track(&[(0, 1., 2.), (1, 3., 3.)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_GREEN);
    p.pick(0.98);
    p.frame(0.99, &[]);
    assert_eq!(p.session.game().state().score, 50.);
    p.frame(1.05, &[]);
    assert_eq!(p.session.game().state().score, 52.5);
    p.frame(1.05, &[]);
    assert_eq!(p.session.game().state().score, 52.5);
    p.frame(2., &[]);
    assert_eq!(p.session.game().state().score, 100.);
}

#[test]
fn sustain_release_credits_the_interval_since_the_last_frame() {
    for previous in [1.95, 1.984, 2.] {
        let track = make_track(&[(0, 1., 2.), (1, 3., 3.)]);
        let mut p = Player::new(&track, false, EXPERT);
        p.press(0.9, GUITAR_GREEN);
        p.pick(1.);
        p.frame(previous, &[]);
        p.release(2., GUITAR_GREEN);
        p.press(2.9, GUITAR_RED);
        p.pick(3.);
        assert_eq!(
            p.session.displayed_score(),
            10_000,
            "previous frame {previous}"
        );
        assert!((p.session.game().state().meter - 150.).abs() < 1e-5);
    }
}

#[test]
fn picking_a_hammered_sustain_does_not_repeat_its_first_ticks() {
    let track = make_track(&[(0, 1., 1.), (1, 1.1, 2.1)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_GREEN);
    p.pick(1.);
    p.press(1.1, GUITAR_RED);
    p.frame(1.116, &[]);
    p.pick(1.125);
    p.frame(2.1, &[]);
    let state = p.session.game().state();
    assert_eq!(state.streak, 2);
    assert!((state.score - 150.).abs() < 1e-9, "score {}", state.score);
    assert!((state.meter - 150.).abs() < 1e-5);
}

#[test]
fn holding_a_sustain_scores_over_time() {
    let track = make_track(&[(0, 1.0, 3.0), (1, 4.0, 4.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(0.9, GUITAR_GREEN);
    p.pick(1.0);
    let after_pick = p.session.game().state().score;
    let mut t = 1.1;
    while t <= 2.0 + 1e-9 {
        p.frame(t, &[]);
        t += 0.1;
    }
    assert!((p.session.game().state().score - after_pick - 50.0).abs() <= 1e-6); // 50 points per second held
    p.release(2.0, GUITAR_GREEN);
    p.frame(2.5, &[]);
    assert!((p.session.game().state().score - after_pick - 50.0).abs() <= 1e-6); // Nothing more once released
}

#[test]
fn holding_the_last_chord_to_the_end_is_safe() {
    // m_chordIt reaches end() while the last sustain is still held (issue #768)
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 4.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.press(1.9, GUITAR_RED);
    p.pick(2.0);
    let mut t = 2.1;
    while t < 4.5 {
        p.frame(t, &[]);
        t += 0.1;
    }
    assert!(((p.session.game().state().score) - (50.0 + 2.0 * 50.0)).abs() <= 1e-6);
}

#[test]
fn update_marks_chords_passed() {
    // Mark passed chords even when no notes are drawn.
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, false, EXPERT);
    p.frame(1.5, &[]);
    assert!(p.session.game().chords()[0].passed);
    assert!(!p.session.game().chords()[1].passed);
}

#[test]
fn perfect_drum_score_survives_a_rounded_scale_factor() {
    let notes: Vec<_> = (1..=97).map(|i| (0, f64::from(i), f64::from(i))).collect();
    let mut p = Player::new(&make_track(&notes), true, EXPERT);
    for (_, time, _) in notes {
        p.press(time, DRUMS_KICK);
    }
    assert_eq!(p.session.displayed_score(), 10_000);
}

#[test]
fn perfect_drum_score_is_independent_of_midi_note_length() {
    for length in [0., 0.25] {
        let track = make_track(&[(0, 1., 1. + length), (1, 2., 2. + length)]);
        let mut p = Player::new(&track, true, EXPERT);
        p.press(1., DRUMS_KICK);
        p.press(2., DRUMS_RED);
        assert_eq!(p.session.displayed_score(), 10_000, "length {length}");
    }
}

#[test]
fn drum_hit_on_time() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 1.0, 1.0), (2, 2.0, 2.0)]);
    let mut p = Player::new(&track, true, EXPERT);
    p.press(1.0, DRUMS_KICK);
    assert_eq!(p.session.game().state().streak, 0); // Chord not complete yet
    p.press(1.01, DRUMS_RED);
    assert_eq!(p.session.game().state().streak, 1);
    assert_eq!(p.session.game().chords()[0].status, 2);
}

#[test]
fn wrong_drum_pad_is_penalised_once() {
    let track = make_track(&[(0, 1.0, 1.0), (1, 2.0, 2.0)]);
    let mut p = Player::new(&track, true, EXPERT);
    p.press(1.0, DRUMS_KICK);
    assert_eq!(p.session.game().state().score, 50.0);
    p.press(1.5, DRUMS_YELLOW);
    assert_eq!(p.sounds.misses.borrow().len(), 1);
    assert_eq!(p.sounds.random_calls.get(), 0);
    assert_eq!(p.sounds.misses.borrow()[0], "drum hi-hat");
    assert_eq!(p.session.game().state().score, 0.0); // One penalty of 50 points
}

#[test]
fn kids_mode_accepts_any_drum_pad() {
    let mut track = Part {
        name: "drums".into(),
        ..Part::default()
    };
    let kids = 0x3c;
    track.lane_mut(kids + 1).notes.push(Span {
        begin: 1.0,
        end: 1.0,
    });
    track.lane_mut(kids + 1).notes.push(Span {
        begin: 2.0,
        end: 2.0,
    });
    let mut p = Player::new(&track, true, KIDS);
    p.press(1.0, DRUMS_GREEN);
    assert_eq!(p.session.game().state().streak, 1);
    assert!(p.sounds.misses.borrow().is_empty());
}

#[test]
fn wrong_drum_pad_on_time_is_a_miss() {
    // A pad that is not in the chord used to count as a hit the first time (m_notes[nullptr] was 0)
    let track = make_track(&[(0, 1.0, 1.0), (0, 2.0, 2.0), (0, 3.0, 3.0)]);
    let mut p = Player::new(&track, true, EXPERT);
    p.press(1.0, DRUMS_YELLOW);
    assert_eq!(p.sounds.misses.borrow().len(), 1);
    assert_eq!(p.session.game().state().streak, 0);
    assert_eq!(p.session.game().chords()[0].status, 0);
    p.press(2.0, DRUMS_YELLOW);
    assert_eq!(p.sounds.misses.borrow().len(), 2);
}

#[test]
fn drum_chord_counts_each_pad_once() {
    // The wrong pad used to raise the status of a chord above its polyphony
    let track = make_track(&[(0, 1.0, 1.0), (0, 2.0, 2.0)]);
    let mut p = Player::new(&track, true, EXPERT);
    p.press(1.0, DRUMS_YELLOW);
    p.press(1.01, DRUMS_KICK);
    p.press(1.02, DRUMS_KICK);
    assert_eq!(p.session.game().chords()[0].status, 1);
    assert_eq!(p.sounds.misses.borrow().len(), 2); // The wrong pad and the second kick
}

#[test]
fn queued_drums_are_scored_at_individual_strike_times() {
    let track = make_track(&[(0, 1., 1.), (1, 1.2, 1.2)]);
    let mut p = Player::new(&track, true, EXPERT);
    WALL.set(10_000_000_000);
    for (button, time) in [(DRUMS_KICK, 11_000_000_000), (DRUMS_RED, 11_200_000_000)] {
        let mut event = p.device.source.raw(0, 1., time);
        event.device = p.device.device;
        event.button = button;
        p.device.events.push(event);
    }
    p.frame(1.4, &[]);
    assert_eq!(p.session.game().state().streak, 2);
    assert_eq!(p.session.game().state().score, 100.);
}
