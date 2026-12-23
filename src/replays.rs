//! Recorded gameplay using only song and input times. Every entry
//! hashes all frames, including frames whose state did not change.
use crate::{dance, guitar};
use serde_json::Value;
use std::fs;

// File, frames, timed hash, frame-time hash.
#[rustfmt::skip]
const RECORDINGS: &[(&str, usize, u64, u64)] = &[
    ("A-bass-medium-sloppy.json",             1498, 0xbab912fc484ef693, 0xb00f793982665047),
    ("A-drums-expert-good.json",              1593, 0x202dbffa367afbda, 0x339948b234778bea),
    ("A-drums-hard-sloppy.json",              1601, 0x8d3244bb8506004f, 0x01343cf504fd1bee),
    ("A-guitar-expert-good.json",             1601, 0x7b3cd06a2d75b500, 0xf080ca86c98cad47),
    ("B-drums-easy-sloppy.json",              1695, 0x0c3deb0a16de5688, 0x08d9bd1afd15c6e4),
    ("B-drums-expert-good-lefty.json",        1544, 0xe24c755467f31ce8, 0x10b49242d06988eb),
    ("B-guitar-hard-sloppy.json",             1322, 0xe5e8e4a7e97906ac, 0x2f22741e9fead670),
    ("B-guitar-kids-sloppy.json",             1485, 0x65bc39c177097656, 0x1a362b548d70dfe1),
    ("C-dance-double-medium-good.json",       2492, 0x762e6633f90a91d7, 0xfedb17ea0b7c3ec7),
    ("C-dance-single-challenge-sloppy.json",  1430, 0x2188bcb491c6ecf7, 0xb8eeb0023e427b22),
    ("C-dance-single-hard-good.json",         1393, 0xf70a08dd2d0ef5d6, 0xfb43985227704f8a),
    ("D-dance-single-beginner-sloppy.json",   1060, 0xdd296f3c3a2cf8b1, 0xfc73b8bbab96986b),
    ("D-dance-single-hard-fast.json",          908, 0x3d16bcf0710b00cd, 0x6ba1a505d1f8c41b),
    ("D-dance-solo-medium-sloppy.json",       1317, 0x59302a6e1576e082, 0x9431b18d84a02121),
];

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn index(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

// A decoder that has not acquired its audio clock yet reports NaN.
// Both game recorders serialize that value as a JSON null.
fn song_time(value: &Value) -> f64 {
    if value.is_null() {
        f64::NAN
    } else {
        number(value)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct State {
    score: f64,
    streak: i32,
    longest: i32,
    meter: f64,
}

// Chart milliseconds and zero-based pad, fret or panel.
type Note = (u32, usize);

#[derive(Debug, Default)]
struct Trace {
    frames: usize,
    hash: u64,
    checks: usize,
    mismatches: usize,
    details: Vec<String>,
    max_score_diff: f64,
    max_meter_diff: f64,
    actual: State,
    hits: Vec<Note>,
}

impl Trace {
    fn record(&mut self, state: State) {
        self.actual = state;
        for byte in state
            .score
            .to_le_bytes()
            .into_iter()
            .chain(state.streak.to_le_bytes())
            .chain(state.longest.to_le_bytes())
            .chain(state.meter.to_le_bytes())
        {
            self.hash = (self.hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
        self.frames += 1;
    }

    fn compare(&mut self, expected: State, entry: usize, time: f64) {
        self.checks += 1;
        let actual = self.actual;
        let scale = expected.score.abs().max(1.);
        let score = (actual.score - expected.score).abs();
        let meter_scale = expected.meter.abs().max(1.);
        let meter = (actual.meter - expected.meter).abs();
        self.max_score_diff = self.max_score_diff.max(score / scale);
        self.max_meter_diff = self.max_meter_diff.max(meter / meter_scale);
        if score <= 1e-12 * scale
            && meter <= 1e-12 * meter_scale
            && actual.streak == expected.streak
            && actual.longest == expected.longest
        {
            return;
        }

        self.mismatches += 1;
        if self.details.len() < 5 {
            self.details.push(format!(
                "entry {entry} at {time:.3}s, got {actual:?}, expected {expected:?}"
            ));
        }
    }
}

fn check_player(report: &Value, player: &Value) -> Trace {
    let song = &report["song"];
    let config = &player["settings"];
    let penalty = config["game/instrument_miss_penalty"].as_bool().unwrap();
    let dancing = player["instrument"] == "dance";
    let mut guitar = guitar::Guitar::new(guitar::Mode {
        drums: player["instrument"] == "drums",
        pro: player["proMode"].as_bool().unwrap_or(false),
        big_rock_ending: song["hasBRE"].as_bool().unwrap_or(false),
    });
    let mut dance = dance::new_dance(
        song["stops"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| dance::types::Stop {
                time: number(&s[0]),
                duration: number(&s[1]),
            })
            .collect(),
    );
    let mut settings = guitar::types::Settings {
        miss_penalty: penalty,
        ..Default::default()
    };
    let mut frame = None;
    let mut trace = Trace {
        hash: 0xcbf29ce484222325u64,
        ..Default::default()
    };
    let mut expected = State::default();
    let mut frame_time = 0.;
    let end = serde_json::json!(["end"]);
    for (entry, event) in player["events"]
        .as_array()
        .unwrap()
        .iter()
        .chain([&end])
        .enumerate()
    {
        let kind = event[0].as_str().unwrap();
        if matches!(kind, "f" | "s" | "d" | "end")
            && let Some(time) = frame.take()
        {
            let (score, streak, longest, meter) = if dancing {
                dance.update(time, penalty);
                let s = dance.score();
                (s.points, s.streak, s.longest, 0.0)
            } else {
                guitar.update(time, settings);
                let s = guitar.state();
                (s.score, s.streak, s.longest, s.meter)
            };
            frame_time = time;
            trace.record(State {
                score,
                streak,
                longest,
                meter,
            });
            // Only state changes are written. A frame without an explicit
            // state must still match the previously recorded result.
            if kind != "s" {
                trace.compare(expected, entry, time);
            }
        }
        match kind {
            "c" => {
                let chart = &player["charts"][index(&event[1])];
                if dancing {
                    dance.set_steps(
                        chart["notes"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|n| dance::types::Step {
                                begin: number(&n[0]),
                                end: number(&n[1]),
                                panel: index(&n[2]) as u32,
                                mine: n[3] == "M",
                                ..Default::default()
                            })
                            .collect(),
                    );
                } else {
                    let level = index(&chart["level"]);
                    let name = ["kids", "easy", "medium", "hard", "expert"][level];
                    settings.miss_volume_percent[level] =
                        index(&config[format!("audio/miss_volume_{name}")]) as u32;
                    let lanes: Vec<_> = chart["notes"]
                        .as_object()
                        .unwrap()
                        .iter()
                        .map(|(pitch, notes)| guitar::types::Lane {
                            pitch: pitch.parse().unwrap(),
                            notes: notes
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|n| guitar::types::Span {
                                    begin: number(&n[0]),
                                    end: number(&n[1]),
                                })
                                .collect(),
                        })
                        .collect();
                    assert!(guitar.select(&lanes, level as u32));
                }
            }
            "f" if dancing => frame = Some(dance.queued_frame(song_time(&event[1])).time),
            "f" => {
                let t = song_time(&event[1]);
                guitar.begin_frame(t);
                frame = Some(t);
            }
            "p" => guitar.set_pressed(index(&event[1]) as u32, event[2].as_bool().unwrap()),
            "i" if dancing => dance.input(
                event[4]
                    .as_f64()
                    .map_or_else(|| frame.unwrap(), |t| dance.chart_time(t)),
                index(&event[1]) as u32,
                number(&event[2]) != 0.0,
                penalty,
            ),
            "i" => {
                let button = index(&event[1]) as u32;
                // Old reports also include the random component in the recorded impulse.
                let value = if button == crate::input::GUITAR_WHAMMY {
                    number(&event[3])
                } else {
                    number(&event[2])
                };
                guitar.input(
                    event[4].as_f64().unwrap_or_else(|| frame.unwrap()),
                    button,
                    value,
                    settings,
                );
            }
            "d" => {}
            "j" if dancing => dance.reset_score(),
            "j" => guitar.reset_score(),
            "s" => {
                expected = State {
                    score: number(&event[1]),
                    streak: i32::try_from(event[2].as_i64().unwrap()).unwrap(),
                    longest: i32::try_from(event[3].as_i64().unwrap()).unwrap(),
                    meter: if dancing { 0. } else { number(&event[4]) },
                };
                trace.compare(expected, entry, frame_time);
            }
            "end" => {}
            _ => panic!("unexpected event {event}"),
        }
    }
    for step in dance
        .steps()
        .iter()
        .filter(|s| !s.mine && s.hit && s.score > 0)
    {
        trace
            .hits
            .push(((step.begin * 1000.).round() as u32, step.panel as usize));
    }
    for chord in guitar.chords() {
        for (fret, &hit) in chord.event.iter().enumerate() {
            if hit != 0 {
                trace
                    .hits
                    .push(((chord.begin * 1000.).round() as u32, fret));
            }
        }
    }
    trace
}

fn remove_input_times(report: &mut Value) {
    for event in report["players"][0]["events"].as_array_mut().unwrap() {
        if event[0] == "i" {
            assert!(event[4].is_number());
            event.as_array_mut().unwrap().truncate(4);
        }
    }
}

#[test]
fn matches_recorded_frame_hashes() {
    for &(name, frames, hash, legacy_hash) in RECORDINGS {
        let mut report = report_file(format!("tests/replays/{name}"));
        let trace = check_player(&report, &report["players"][0]);
        assert_eq!((trace.frames, trace.hash), (frames, hash), "{name}");
        remove_input_times(&mut report);
        let legacy = check_player(&report, &report["players"][0]);
        assert_eq!(
            (legacy.frames, legacy.hash),
            (frames, legacy_hash),
            "{name}"
        );
    }
}

#[test]
fn band_replays_need_neither_draw_events_nor_wall_clocks() {
    for &(name, frames, hash, _) in RECORDINGS {
        let mut report = report_file(format!("tests/replays/{name}"));
        let player = &mut report["players"][0];
        if player["instrument"] == "dance" {
            continue;
        }
        let events = player["events"].as_array_mut().unwrap();
        events.retain(|event| event[0] != "d");
        for event in events {
            if event[0] == "f" {
                event.as_array_mut().unwrap().truncate(2);
            }
        }
        let trace = check_player(&report, &report["players"][0]);
        assert_eq!((trace.frames, trace.hash), (frames, hash), "{name}");
    }
}

fn report_file(path: impl AsRef<std::path::Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn recorded_states_match_after_every_update() {
    let mut paths: Vec<_> = fs::read_dir("tests/replays")
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    assert!(paths.len() >= 14);
    for path in paths {
        let report = report_file(&path);
        for player in report["players"].as_array().unwrap() {
            let trace = check_player(&report, player);
            eprintln!("{}: {} frames checked", path.display(), trace.frames);
            assert!(trace.frames > 500);
            assert!(trace.checks >= trace.frames);
            assert_eq!(trace.mismatches, 0, "{} {trace:?}", path.display());
        }
    }
}

#[test]
fn a_changed_note_score_is_detected_in_both_engines() {
    for (name, delta) in [
        ("A-bass-medium-sloppy.json", 50.),
        ("D-dance-single-hard-fast.json", 1.),
    ] {
        let mut report = report_file(format!("tests/replays/{name}"));
        let events = report["players"][0]["events"].as_array_mut().unwrap();
        let event = events
            .iter_mut()
            .find(|e| e[0] == "s" && number(&e[1]) > 1000.)
            .unwrap();
        event[1] = Value::from(number(&event[1]) + delta);
        assert!(check_player(&report, &report["players"][0]).mismatches > 0);
    }
}

#[test]
fn frames_before_the_audio_clock_starts_round_trip_through_json() {
    let mut report = report_file("tests/replays/D-dance-single-hard-fast.json");
    let events = report["players"][0]["events"].as_array_mut().unwrap();
    let first = events.iter().position(|e| e[0] == "f").unwrap();
    events.insert(first, serde_json::json!(["f", null, 0.0]));
    let trace = check_player(&report, &report["players"][0]);
    assert_eq!(trace.frames, 909);
    assert_eq!(trace.mismatches, 0);
}

#[test]
fn input_times_restore_all_32_notes_missed_at_frame_time() {
    let cases: &[(&str, &[Note])] = &[
        ("B-drums-easy-sloppy.json", &[(42500, 1), (69500, 2)]),
        ("B-drums-expert-good-lefty.json", &[(7500, 1)]),
        ("B-guitar-hard-sloppy.json", &[(43000, 4), (69250, 1)]),
        (
            "C-dance-single-challenge-sloppy.json",
            &[
                (5250, 2),
                (10750, 1),
                (15625, 1),
                (22625, 3),
                (27125, 3),
                (49000, 3),
                (55375, 2),
            ],
        ),
        (
            "D-dance-single-beginner-sloppy.json",
            &[(26400, 1), (45200, 1), (48000, 0), (49200, 0)],
        ),
        (
            "D-dance-single-hard-fast.json",
            &[
                (3400, 0),
                (4200, 2),
                (4400, 2),
                (4400, 3),
                (5200, 2),
                (5200, 3),
                (9600, 1),
                (19600, 2),
                (30400, 2),
                (32400, 3),
                (38800, 3),
                (46600, 0),
                (46600, 2),
            ],
        ),
        (
            "D-dance-solo-medium-sloppy.json",
            &[(4800, 5), (32400, 1), (47200, 0)],
        ),
    ];
    let mut restored = 0;
    for &(name, notes) in cases {
        let mut report = report_file(format!("tests/replays/{name}"));
        let timed = check_player(&report, &report["players"][0]);
        remove_input_times(&mut report);
        let legacy = check_player(&report, &report["players"][0]);
        for note in notes {
            assert!(
                !legacy.hits.contains(note),
                "{name} {note:?} was already hit"
            );
            assert!(timed.hits.contains(note), "{name} {note:?} still missed");
            restored += 1;
        }
    }
    assert_eq!(restored, 32);
}
