use performous::dance::{
    beats, layout, new_dance,
    types::{Step, Stop},
};

#[test]
fn atlas_and_pad_spacing() {
    for (mode, order) in [
        ("dance-single", &[0, 1, 2, 3][..]),
        ("pump-single", &[0, 1, 3, 4, 2]),
        ("ez2-single", &[0, 1, 3, 4, 2]),
        ("para-single", &[0, 1, 3, 4, 2]),
        ("dance-solo", &[0, 2, 3, 5, 1, 4]),
        ("ez2-real", &[0, 2, 4, 6, 1, 5, 3]),
        ("dance-double", &[0, 3, 4, 7, 1, 6, 2, 5]),
        ("dance-couple", &[0, 3, 4, 7, 1, 6, 2, 5]),
        ("pump-double", &[0, 3, 4, 7, 1, 6, 2, 5, -1, -1]),
        ("pump-couple", &[0, 3, 4, 7, 1, 6, 2, 5, -1, -1]),
        ("ez2-double", &[0, 3, 4, 7, 1, 6, 2, 5, -1, -1]),
    ] {
        let pad = layout(mode);
        assert_eq!(pad.panels as usize, order.len());
        assert_eq!(pad.width, 4.0);
        for (x, slot) in pad.x.iter().zip(order) {
            assert_eq!(
                *x,
                pad.scale * (-0.5 * order.len() as f32 + *slot as f32 + 0.5)
            );
        }
    }
    assert_eq!(layout("unknown").panels, 0);
}

#[test]
fn stops_freeze_display_without_consuming_the_gameplay_notification() {
    let mut game = new_dance(vec![
        Stop {
            time: 1.0,
            duration: 0.5,
        },
        Stop {
            time: 2.0,
            duration: 1.0,
        },
    ]);
    assert_eq!(game.chart_time(1.25), 1.0);
    assert!(game.begin_frame(1.25).stopped);
    assert!(!game.begin_frame(1.3).stopped);
    assert_eq!(game.chart_time(3.0), 2.0);
    assert_eq!(game.chart_time(4.0), 2.5);
    let mut strip = vec![];
    beats(1.0, &[0.0, 1.0, 2.0, 3.0, 4.0], &mut strip);
    assert_eq!(strip.len(), 4);
    assert_eq!(strip[1].y, layout("dance-single").cursor);
    assert_eq!(strip[1].alpha, 1.0);
    assert_eq!(strip[3].alpha, 0.0);
    assert_eq!(strip[3].texture, -0.75);
    beats(0.0, &[], &mut strip);
    assert!(strip.is_empty());
}

#[test]
fn long_hold_crosses_offscreen_taps_and_releases_at_the_right_time() {
    let mut game = new_dance(vec![]);
    let pad = layout("dance-single");
    let step = |begin, end, panel| Step {
        begin,
        end,
        panel,
        ..Step::default()
    };
    game.set_steps(vec![
        step(0.0, 0.0, 2),
        step(1.0, 10.0, 0),
        Step {
            mine: true,
            ..step(1.2, 1.2, 1)
        },
        step(3.25, 3.25, 3),
        step(5.0, 5.0, 0),
        step(1.25, 1.25, 99),
    ]);
    let mut visible = vec![];
    game.begin_frame(1.0);
    game.input(1.0, 0, true, false);
    game.input(1.2, 1, true, false);
    game.arrows(1.25, &pad, &mut visible);
    assert_eq!(visible.len(), 3);
    let mine = &visible[0];
    assert_eq!((mine.kind, mine.y, mine.glow), (3, pad.cursor, true));
    assert_eq!(visible[1].kind, 1);
    let hold = &visible[2];
    assert_eq!((hold.kind, hold.y, hold.holding), (2, pad.cursor, true));
    assert_eq!(hold.middle, hold.length - 0.4);
    game.input(1.5, 0, false, false);
    game.arrows(1.75, &pad, &mut visible);
    let released = visible.last().unwrap();
    assert!(released.y < pad.cursor && released.glow && !released.holding);
    game.arrows(f64::NAN, &pad, &mut visible);
    assert!(visible.is_empty());
}

#[test]
fn parsed_modes_keep_first_duplicate_and_drop_arrows_without_losing_headers() {
    use performous::{
        charts::{
            dance_tracks,
            types::{Arrow, Steps, Stop as Pause},
        },
        dance::{playable, player},
    };
    let track = |mode: &str, difficulty, name: &str| Steps {
        mode: mode.into(),
        difficulty,
        description: name.into(),
        arrows: vec![
            Arrow {
                begin: 1.,
                end: 2.,
                panel: 1,
                kind: b'2',
                phase: 0.,
            },
            Arrow {
                begin: 1.75,
                end: 1.75,
                panel: 3,
                kind: b'M',
                phase: 0.75,
            },
            Arrow {
                begin: 1.,
                end: f64::NAN,
                panel: 2,
                ..Default::default()
            },
            Arrow {
                panel: 10,
                ..Default::default()
            },
        ],
    };
    let mut charts = dance_tracks(
        vec![
            track("dance-single", 3, "first"),
            track("dance-double", 4, "double"),
            track("dance-single", 2, "medium"),
            track("dance-single", 3, "duplicate"),
        ],
        vec![Pause {
            begin: 0.5,
            duration: 1.,
        }],
    );
    assert_eq!(charts.tracks.len(), 3);
    assert_eq!(charts.find_steps("dance-single", 4), charts.tracks.len());
    let index = charts.find_steps("dance-single", 3);
    assert_eq!(index, 2);
    assert_eq!(charts.tracks[index].description, "first");
    let steps = playable(&charts.tracks[index]);
    assert_eq!(steps.len(), 2);
    assert!(steps[1].mine && !steps[0].mine);
    let mut game = player(&charts);
    game.set_steps(steps);
    assert_eq!(game.chart_time(2.), 1.);
    assert_eq!(game.steps()[0].panel, 3);
    charts.drop_steps();
    assert_eq!(charts.tracks.len(), 2);
    assert!(charts.tracks.iter().all(|t| t.arrows.is_empty()));
    assert_eq!(charts.tracks[0].mode, "dance-double");
    assert_eq!(charts.tracks[1].mode, "dance-single");
}

#[test]
fn live_session_applies_stops_before_input_and_resets_the_join_counter() {
    use performous::{
        charts::types::{DanceTracks, Stop},
        dance::{session, types::Step},
        instrument::participate,
    };
    let mut pad = session(&DanceTracks {
        stops: vec![Stop {
            begin: 1.,
            duration: 2.,
        }],
        ..Default::default()
    });
    let mut participant = participate(-1.);
    assert!(pad.notes_begin().is_infinite());
    pad.select_steps(
        "dance-single",
        2,
        vec![
            Step {
                begin: 1.,
                end: 1.,
                panel: 0,
                ..Default::default()
            },
            Step {
                begin: 3.,
                end: 3.,
                panel: 1,
                ..Default::default()
            },
        ],
    );
    assert_eq!(pad.level(), 2);
    assert_eq!(pad.notes_begin(), 1.);
    assert_eq!(pad.report().charts()[0].track, "dance-single");
    assert_eq!(pad.report().charts()[0].level, 2);
    let frame = pad.start_frame(1.75, true, &mut participant);
    assert!(frame.stopped);
    assert_eq!(frame.time, 1.);
    pad.press(0, 0, 1.);
    pad.end_frame(false, &mut participant);
    assert_eq!(pad.game().score().streak, 1);
    assert_eq!(pad.displayed_score(), 0);
    pad.start_frame(3.2, true, &mut participant);
    pad.press(0, 0, 0.);
    pad.end_frame(false, &mut participant);
    assert_eq!(participant.passed, 1);
    assert_eq!(pad.displayed_score(), 5000);
    pad.start_frame(5.5, true, &mut participant);
    pad.end_frame(true, &mut participant);
    assert_eq!(participant.passed, 0);
    pad.rejoin();
    assert_eq!(pad.displayed_score(), 0);
    assert_eq!(pad.game().score().longest, 0);
}
