use performous::{
    charts::{
        dance_tracks,
        types::{Arrow, Steps, Stop},
    },
    guitar::types::{Band, Settings},
    input::types::SourceType,
    recording::{Instrument, Options, Recorder, recorder},
};
use serde_json::{Value, json};
use std::fs;

#[test]
fn dance_report_keeps_raw_clock_stops_and_switches_without_disclosing_paths() {
    let dir = std::env::temp_dir().join(format!("performous-record-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let notes = dir.join("private song.sm");
    fs::write(&notes, b"a").unwrap();
    let root = dir.as_os_str().as_encoded_bytes();
    let file = notes.as_os_str().as_encoded_bytes();
    let mut rec = recorder();
    rec.chart("dance-single", 4);
    rec.frame(-0.2);
    rec.frame(1.0);
    rec.input_at(0.98, 1, 1.0, 0.0);
    rec.state(40.0, 1, 1, 0.);
    rec.state(40.0, 1, 1, 0.);
    rec.rejoin();
    rec.chart("dance-single", 4);
    rec.state(0.0, 0, 0, 0.);
    let options = || Options {
        instrument: Instrument::Dance,
        source: SourceType::KEYBOARD,
        delay: 0.03,
        settings: Settings {
            miss_penalty: true,
            ..Default::default()
        },
        lefty: true,
        pro: true,
        bre: true,
    };
    let stops = vec![Stop {
        begin: 1.0,
        duration: 0.5,
    }];
    assert!(
        rec.save_dance(root, file, "test", options(), &Default::default())
            .is_err()
    );
    let charts = dance_tracks(
        vec![Steps {
            mode: "dance-single".into(),
            difficulty: 4,
            arrows: vec![
                Arrow {
                    begin: 0.5,
                    end: 0.5,
                    phase: 0.1,
                    panel: 1,
                    kind: b'M',
                },
                Arrow {
                    begin: 1.0,
                    end: 2.0,
                    phase: 0.2,
                    panel: 2,
                    kind: b'4',
                },
            ],
            ..Default::default()
        }],
        stops,
    );
    let name = rec
        .save_dance(root, file, "test", options(), &charts)
        .unwrap();
    let report = dir.join("reports").join("performous-report-1.json");
    assert_eq!(name, report.as_os_str().as_encoded_bytes());
    let data = fs::read_to_string(report).unwrap();
    assert!(!data.contains("private song"));
    let value: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        value["song"],
        json!({"fingerprint":"fnv1a64:af63dc4c8601ec8c","format":".sm","stops":[[1.0,0.5]]})
    );
    let player = &value["players"][0];
    assert_eq!(
        player["settings"],
        json!({"audio/controller_delay":0.03,"game/instrument_miss_penalty":true})
    );
    assert!(player.get("lefty").is_none() && player.get("proMode").is_none());
    assert_eq!(player["device"], "keyboard");
    assert_eq!(
        player["charts"],
        json!([{"difficulty":"Challenge","level":4,"track":"dance-single","notes":[[0.5,0.5,1,"M"],[1.0,2.0,2,"4"]]}])
    );
    let events = player["events"].as_array().unwrap();
    assert_eq!(events[0], json!(["c", 0]));
    assert_eq!(events[1][1], -0.2);
    assert_eq!(events[2][1], 1.0);
    assert!(events[2][2].as_f64().unwrap() >= events[1][2].as_f64().unwrap());
    assert_eq!(
        &events[3..],
        json!([
            ["i", 1, 1.0, 0.0, 0.98],
            ["s", 40.0, 1, 1, 0.0],
            ["j"],
            ["c", 0],
            ["s", 0.0, 0, 0, 0.0]
        ])
        .as_array()
        .unwrap()
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn band_reports_borrow_only_the_selected_difficulty_and_special_lanes() {
    use performous::guitar::{cached_band, types::Span};
    let mut band = cached_band(true, true, true);
    band.add_header("Bass");
    band.add_header("Guitar");
    assert_eq!(band.parts.len(), 7);
    assert!(band.parts.windows(2).all(|p| p[0].name > p[1].name));
    assert!(band.part_index("invalid").is_err());
    let mut rec = recorder();
    for (name, level) in [("Guitar", 4), ("Bass", 2)] {
        let index = band.part_index(name).unwrap();
        let track = &mut band.parts[index];
        for pitch in [103, 72, 96, 110, 75, 96, 124] {
            track
                .lane_mut(pitch)
                .notes
                .push(Span { begin: 1., end: 2. });
        }
        assert!(track.frets.windows(2).all(|p| p[0].pitch < p[1].pitch));
        rec.chart(name, level);
    }

    let dir = std::env::temp_dir().join(format!("performous-band-report-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.as_os_str().as_encoded_bytes();
    let options = || Options {
        instrument: Instrument::Guitar,
        source: SourceType::JOYSTICK,
        delay: 0.,
        settings: Settings::default(),
        lefty: false,
        pro: false,
        bre: true,
    };
    rec.save_band(root, b"song.mid", "test", options(), &band)
        .unwrap();
    let output = fs::read(dir.join("reports/performous-report-1.json")).unwrap();
    let value: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        value["players"][0]["charts"][0]["notes"],
        json!({
            "96":[[1.,2.],[1.,2.]],"103":[[1.,2.]],"110":[[1.,2.]],"124":[[1.,2.]]
        })
    );
    assert_eq!(
        value["players"][0]["charts"][1]["notes"],
        json!({"72":[[1.,2.]],"75":[[1.,2.]],"103":[[1.,2.]],"110":[[1.,2.]],"124":[[1.,2.]]})
    );
    band.drop_notes();
    assert!(band.has("Guitar") && band.parts.iter().all(|p| p.frets.is_empty()));
    rec.chart("missing", 3);
    assert!(
        rec.save_band(root, b"song.mid", "test", options(), &band)
            .is_err()
    );
    fs::remove_dir_all(dir).unwrap();
}

struct Reports(std::path::PathBuf);

impl Reports {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "performous-recording-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn save(&self, rec: &Recorder, source: &std::path::Path, band: &Band) -> Value {
        let options = Options {
            instrument: Instrument::Guitar,
            source: SourceType::NONE,
            delay: 0.,
            settings: Settings::default(),
            lefty: false,
            pro: false,
            bre: false,
        };
        let name = rec
            .save_band(
                self.0.as_os_str().as_encoded_bytes(),
                source.as_os_str().as_encoded_bytes(),
                "test",
                options,
                band,
            )
            .unwrap();
        let data = fs::read(std::str::from_utf8(&name).unwrap()).unwrap();
        serde_json::from_slice(&data).unwrap()
    }
}

impl Drop for Reports {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn events(rec: &Recorder) -> Vec<Value> {
    let mut band = Band::default();
    for selection in rec.charts() {
        band.add_header(&selection.track);
    }
    let report = Reports::new().save(rec, std::path::Path::new(""), &band);
    report["players"][0]["events"].as_array().unwrap().clone()
}

#[test]
fn engine_calls_keep_their_order_and_monotonic_wall_clock() {
    let mut rec = recorder();
    rec.chart("Guitar", 4);
    rec.frame(1.5);
    rec.pressed(1, true);
    rec.input(11, 1., 0.);
    rec.state(50., 1, 1, 50.);
    rec.frame(1.52);
    let e = events(&rec);
    assert_eq!(e.len(), 6);
    assert_eq!(e[0], json!(["c", 0]));
    assert_eq!(e[1][0], "f");
    assert_eq!(e[1][1], 1.5);
    assert_eq!(e[2], json!(["p", 1, true]));
    assert_eq!(e[3], json!(["i", 11, 1., 0.]));
    assert_eq!(e[4], json!(["s", 50., 1, 1, 50.]));
    assert_eq!(e[5][0], "f");
    assert_eq!(e[5][1], 1.52);
    assert!(e[5][2].as_f64().unwrap() >= e[1][2].as_f64().unwrap());
}

#[test]
fn initial_and_repeated_states_are_omitted() {
    let mut rec = recorder();
    rec.state(0., 0, 0, 0.);
    rec.state(30., 1, 1, 30.);
    rec.state(30., 1, 1, 30.);
    assert_eq!(events(&rec), [json!(["s", 30., 1, 1, 30.])]);
}

#[test]
fn returning_to_a_chart_reuses_its_first_index() {
    let mut rec = recorder();
    rec.chart("Guitar", 4);
    rec.chart("Bass", 3);
    rec.chart("Guitar", 4);
    assert_eq!(rec.charts().len(), 2);
    assert_eq!(events(&rec)[2], json!(["c", 0]));
}

#[test]
fn expert_chart_keeps_solos_and_excludes_hard_notes() {
    use performous::guitar::{cached_band, types::Span};
    let mut rec = recorder();
    rec.chart("Guitar", 4);
    let mut band = cached_band(false, false, true);
    for pitch in [96, 84, 103] {
        let note = if pitch == 103 {
            Span {
                begin: 0.,
                end: 10.,
            }
        } else {
            Span {
                begin: 1.,
                end: 1.5,
            }
        };
        band.parts[0].lane_mut(pitch).notes.push(note);
    }
    let report = Reports::new().save(&rec, std::path::Path::new(""), &band);
    assert_eq!(
        report["players"][0]["charts"][0]["notes"],
        json!({"96":[[1.,1.5]],"103":[[0.,10.]]})
    );
}

#[test]
fn matching_note_contents_get_the_same_fingerprint_and_separate_reports() {
    let reports = Reports::new();
    let rec = recorder();
    let band = Band::default();
    let save = |name: &str| {
        let path = reports.0.join(name);
        fs::write(&path, b"a").unwrap();
        reports.save(&rec, &path, &band)
    };
    let first = save("performous_fingerprint_a.txt");
    let second = save("performous_fingerprint_b.txt");
    assert_eq!(first["song"]["fingerprint"], "fnv1a64:af63dc4c8601ec8c");
    assert_eq!(first["song"], second["song"]);
    assert!(!first.to_string().contains("performous_fingerprint"));
    assert!(reports.0.join("reports/performous-report-2.json").is_file());
}
