use performous::charts::types::SungNote as Note;
use performous::graph::{self, types::Pitch};

#[test]
fn dynamic_zoom_has_two_distinct_horizons() {
    let notes = [
        Note {
            begin: 5.0,
            pitch: 40.0,
            ..Default::default()
        },
        Note {
            begin: 6.0,
            pitch: 0.0,
            kind: b'-',
            ..Default::default()
        },
        Note {
            begin: 13.0,
            pitch: 44.0,
            ..Default::default()
        },
        Note {
            begin: 14.0,
            pitch: 60.0,
            ..Default::default()
        },
        Note {
            begin: 20.0,
            pitch: 90.0,
            ..Default::default()
        },
    ];
    let r = graph::scale(&notes, 40.0, 90.0, 5.0, true);
    assert_eq!((r.min1, r.max1, r.min2, r.max2), (40., 60., 40., 44.));
    let r = graph::scale(&notes, 40.0, 90.0, 5.0, false);
    assert_eq!((r.min1, r.max1, r.min2, r.max2), (40., 90., 40., 90.));
}

#[test]
fn caps_crop_on_short_notes_and_interpolate_on_slides() {
    let view = graph::project(0., 60., 42., 0.5, 0., 0.);
    let mut n = Note {
        begin: 0.,
        end: 0.,
        pitch: 54.,
        previous: 48.,
        kind: b':',
        ..Default::default()
    };
    let short = view.bar(&n, 1.0).vertices;
    assert_eq!(short[2].position[0], short[4].position[0]);
    assert_eq!((short[2].uv[0], short[4].uv[0]), (0.25, 0.75));
    n.end = 1.0;
    let slide = view.bar(&n, 1.0).vertices;
    assert_eq!((slide[2].uv[0], slide[4].uv[0]), (0.5, 0.5));
    assert!(
        slide[0].position[1] > slide[2].position[1]
            && slide[2].position[1] > slide[4].position[1]
            && slide[4].position[1] > slide[6].position[1]
    );
    let star = view.star(&n, 0.0, false);
    assert_eq!(star.zoom, 0.03125);
    assert_eq!(star.rotation, 0.0);
}

#[test]
fn held_pitch_after_last_note_uses_last_valid_pitch() {
    let view = graph::project(0.06, 72., 60., 0.5, 0., 0.);
    let notes = [
        Note {
            begin: 0.,
            end: 0.01,
            pitch: 69.,
            previous: 69.,
            kind: b':',
            ..Default::default()
        },
        Note {
            begin: 0.01,
            end: 0.01,
            kind: b'-',
            ..Default::default()
        },
    ];
    let mut pitch = [Pitch {
        frequency: 440.,
        db: -20.,
    }; 6];
    pitch[2].frequency = f64::NAN;
    let mut mesh = graph::types::WaveMesh::default();
    let color = performous::vocals::types::StarColor {
        r: 0.1,
        g: 0.2,
        b: 0.3,
        a: 0.4,
    };
    view.wave(&notes, &pitch, 440., 0.5, color, &mut mesh);
    let vertices = &mesh.vertices;
    assert_eq!(vertices.len(), 8);
    assert_eq!(vertices[3].uv[1], 0.5);
    assert_eq!(vertices[0].position[1], vertices[3].position[1]);
    assert!(
        vertices
            .iter()
            .all(|v| v.position[0].is_finite() && v.position[1].is_finite())
    );
    assert_eq!(vertices[3].color, [0.1, 0.2, 0.3, 1.]);
    assert_eq!(mesh.strips.len(), 1);
    assert_eq!((mesh.strips[0].first, mesh.strips[0].count), (3, 5));
    view.wave(&[], &pitch, 440., 0.5, color, &mut mesh);
    assert!(mesh.vertices.is_empty() && mesh.strips.is_empty());
}

#[test]
fn css_linear_colors_preserve_straight_alpha_and_defaults() {
    use graph::Color;
    assert_eq!(Color::default().channels, [1.; 4]);
    assert_eq!(Color::rgb(0.1, 0.2, 0.3).channels, [0.1, 0.2, 0.3, 1.]);
    assert_eq!(
        Color::rgba(0.1, 0.2, 0.3, 0.4).channels,
        [0.1, 0.2, 0.3, 0.4]
    );
    assert_eq!(Color::alpha(0.1).channels, [1., 1., 1., 0.1]);
    assert_eq!(graph::color("#FF00FF"), Color::rgb(1., 0., 1.));
    assert_eq!(graph::color("#FF00FF00"), Color::rgba(1., 0., 1., 0.));
    assert_eq!(graph::color("#ff0000ff"), Color::rgb(1., 0., 0.));
}

#[test]
fn css_palette_matches_the_named_srgb_values() {
    for (name, value) in [
        ("maroon", "#800000FF"),
        ("red", "#FF0000FF"),
        ("green", "#008000FF"),
        ("lime", "#00FF00FF"),
        ("navy", "#000080FF"),
        ("blue", "#0000FFFF"),
        ("purple", "#800080FF"),
        ("fuchsia", "#FF00FFFF"),
        ("olive", "#808000FF"),
        ("yellow", "#FFFF00FF"),
        ("teal", "#008080FF"),
        ("aqua", "#00FFFFFF"),
        ("white", "#FFFFFFFF"),
        ("none", "#00000000"),
        ("black", "#000000FF"),
        ("gray", "#808080FF"),
        ("silver", "#C0C0C0FF"),
    ] {
        let c = graph::color(name);
        assert!(c.known, "{name}");
        assert_eq!(c, graph::color(value), "{name}");
    }
    for name in ["undefined", "White", "BLACK"] {
        let c = graph::color(name);
        assert!(!c.known);
        assert_eq!(c, graph::Color::rgb(1., 0., 1.));
    }
}

#[test]
fn css_alpha_is_linear_and_bad_names_use_the_original_fallback() {
    let c = graph::color("#80000080");
    assert_eq!(c.channels[0], 0.21586053);
    assert_eq!(c.channels[3], 128.0 / 255.0);
    assert_eq!(graph::color("none").channels, [0.; 4]);
    assert!(!graph::color("White").known);
    assert_eq!(graph::color("White").channels, [1., 0., 1., 1.]);
}

#[test]
fn shared_track_keeps_microphone_star_order_and_resets_power_independently() {
    use performous::vocals::types::{Highlights, Light, StarColor};
    let mut effects = Highlights::default();
    effects.reset_stars(2);
    assert!(effects.notes[0].power.is_nan());
    effects.reset_power(2);
    let red = StarColor {
        r: 1.,
        g: 0.,
        b: 0.,
        a: 1.,
    };
    let blue = StarColor {
        r: 0.,
        g: 0.,
        b: 1.,
        a: 1.,
    };
    let light = Light {
        index: 1,
        fade: 0.5,
        power: 0.75,
        star: true,
        finished: false,
    };
    effects.apply(&[light], red);
    effects.apply(
        &[Light {
            power: 0.25,
            ..light
        }],
        blue,
    );
    assert_eq!(effects.notes[1].power, 0.375);
    assert_eq!(effects.notes[0].power, 0.);
    assert_eq!(effects.notes[1].stars, [red, blue]);
    effects.reset_power(2);
    assert_eq!(effects.notes[1].power, 0.);
    assert_eq!(effects.notes[1].stars, [red, blue]);
    effects.apply(
        &[Light {
            finished: true,
            ..light
        }],
        red,
    );
    assert_eq!(effects.notes[1].power, 0.);
    assert_eq!(effects.notes[1].stars, [red, blue, red]);
    effects.reset_stars(2);
    assert!(effects.notes[1].stars.is_empty());
    effects.reset_stars(0);
    assert!(effects.notes.is_empty());
}

#[test]
fn normalized_syllables_share_text_and_feed_the_display_and_scorer() {
    use performous::{
        charts::types::Syllable,
        vocals::{
            new_session,
            types::{Reading, Updates},
        },
    };
    let syllables = vec![
        Syllable {
            kind: b'+',
            begin: 0.,
            end: 1.,
            pitch: 60.,
            previous: 59.,
            text: "é".into(),
        },
        Syllable {
            kind: b'-',
            begin: 1.,
            end: 2.,
            ..Default::default()
        },
    ];
    let mut voice = performous::charts::types::Voice {
        notes: syllables,
        ..Default::default()
    };
    let mut line = voice.take_line();
    assert!(voice.notes.is_empty());
    assert_eq!(line.syllable(0), "é");
    assert_eq!(line.syllable(1), "");
    line.append(Syllable {
        text: "世界 ".into(),
        ..Default::default()
    });
    assert_eq!(line.syllable(2), "世界 ");
    let graph = &line.notes;
    assert_ne!(graph[0].kind, b'-');
    assert_eq!(graph[0].previous, 59.);
    assert_eq!(graph[0].pitch, 60.);
    assert_eq!(graph[1].kind, b'-');
    let mut session = new_session();
    session.add_voice(&line.notes, 1., 2.);
    assert_eq!(line.syllable(0), "é");
    drop(line);
    session.record(
        &[Reading {
            detected: true,
            pitch: 60.,
            frequency: 261.626,
            db: -15.,
        }],
        0,
    );
    let mut updates = Updates::default();
    session.receive(&mut updates);
    assert_eq!(updates.frames.len(), 1);
    assert_eq!(updates.frames[0].feedback.score, 0.01);
}

#[test]
fn scrolling_obeys_strict_edges_and_rewinds_without_resetting_opacity() {
    let line = [
        Note {
            kind: b'-',
            ..Note::default()
        },
        Note {
            begin: 1.,
            end: 2.,
            ..Note::default()
        },
        Note {
            begin: 6.,
            end: 7.,
            ..Note::default()
        },
        Note {
            begin: 7.,
            end: 8.,
            ..Note::default()
        },
    ];
    let mut staff = graph::types::Staff::default();
    staff.scroll(&line, 3.5);
    assert_eq!((staff.first, staff.end), (1, 3));
    assert_eq!(staff.alpha, 0.02);
    staff.scroll(&line, 3.500_001);
    assert_eq!((staff.first, staff.end), (2, 4));
    assert_eq!(staff.alpha, 0.04);
    staff.scroll(&line, 12.);
    assert_eq!((staff.first, staff.end), (4, 4));
    assert_eq!(staff.alpha, 0.02);
    staff.scroll(&line, -2.);
    assert_eq!((staff.first, staff.end), (1, 2));
    assert_eq!(staff.alpha, 0.04);
    staff.scroll(&line, -2.01);
    assert_eq!(staff.alpha, 0.02);
    staff.scroll(&[], 3.);
    assert_eq!((staff.first, staff.end, staff.alpha), (0, 0, 0.));
    for _ in 0..55 {
        staff.scroll(&line, 1.);
    }
    assert!(staff.alpha > 1.0 && staff.alpha <= 1.02);
}

#[test]
fn split_singers_use_separate_halves_and_keep_freestyle_texture_motion() {
    use graph::types::SingerPosition as P;
    for (position, x) in [(P::Left, -0.25), (P::Right, 0.25)] {
        let placement = graph::placement(position);
        assert!(!placement.small_stars);
        assert_eq!((placement.x, placement.y), (x, 0.));
        assert_eq!((placement.width, placement.height), (0.5, 0.5));
    }
    let top = graph::placement(P::Top);
    assert!(top.small_stars);
    assert_eq!(top.y, -0.16);
    assert_eq!(graph::placement(P::Bottom).y, 0.16);
    let view = graph::project(1., 72., 60., 0.5, 0., 0.);
    let strip = view.freestyle(
        &Note {
            begin: 2.,
            end: 3.,
            pitch: 66.,
            ..Note::default()
        },
        2.,
    );
    assert_eq!(strip.width, 0.2);
    assert_eq!(strip.offset, 0.05);
    assert_eq!(strip.height, -view.unit * 12.);
    assert_eq!(strip.y, 0.);
}

#[test]
fn singer_ids_define_order_and_names_only_affect_presentation() {
    use performous::charts::{vocal_part, vocal_parts};
    let mut parts = vocal_parts(0);
    assert_eq!(parts.at_index(parts.resolve("missing")).name, "Vocals");
    assert_eq!(parts.find("missing"), 0);
    parts.insert(vocal_part("Player2", "Amy"));
    parts.insert(vocal_part("Player1", "Zoë"));
    assert_eq!(parts.at_index(parts.resolve("missing")).name, "Zoë");
    assert_eq!(parts.at_index(1).name, "Amy");
    parts.insert(vocal_part("Vocals", "Lead singer"));
    assert_eq!(parts.at_index(parts.resolve("missing")).name, "Lead singer");
    assert_eq!(parts.at_index(3).name, "Vocals");
    parts.insert(vocal_part("Player2", "Bob"));
    assert_eq!(parts.tracks.len(), 3);
    assert_eq!(parts.at_index(parts.resolve("Player2")).name, "Bob");
    parts.erase("Vocals");
    parts.erase("Player1");
    assert_eq!(parts.at_index(parts.resolve("Vocals")).name, "Bob");
    let mut cached = vocal_parts(12);
    assert_eq!(cached.at_index(2).name, "DummyTrack10");
    assert_eq!(cached.at_index(4).name, "DummyTrack2");
}

#[test]
fn lyric_and_score_placement_keep_track_specific_anchors() {
    use performous::{
        graph::{
            score_layout,
            types::{Line, SingerPosition as P},
        },
        textures::{layout, types::Anchor},
    };
    let mut icon = layout(2.0);
    let mut score = layout(3.0);
    let mut rank = layout(4.0);
    for position in [P::Full, P::Left, P::Right, P::Top, P::Bottom] {
        let row = score_layout(position, 9, 3, 0.96, 0.25);
        row.place_score(&mut icon, &mut score);
        row.place_rank(&mut rank);
        if matches!(position, P::Top | P::Bottom) {
            assert_eq!(icon.horizontal, Anchor::End);
            assert_eq!(icon.height, row.icon_size);
            assert_eq!(score.horizontal, Anchor::End);
        } else {
            assert_eq!(icon.horizontal, Anchor::Start);
            assert_eq!(icon.width, row.icon_size);
            assert_eq!(score.horizontal, Anchor::Center);
        }
        assert_eq!(score.height, row.score_size);
        assert_eq!(rank.height, row.rank_size);
        assert_eq!(rank.horizontal, score.horizontal);
        assert_eq!(rank.screen, Anchor::Start);
        assert_eq!(
            rank.vertical,
            if position == P::Bottom {
                Anchor::Center
            } else {
                Anchor::Start
            }
        );
    }
    let mut line = Line {
        bottom: true,
        y: -0.07,
        ..Line::default()
    };
    assert_eq!(line.position().screen, Anchor::End);
    line.bottom = false;
    assert_eq!(line.position().screen, Anchor::Center);
    assert_eq!(line.position().top(0.75), -0.07);
}
