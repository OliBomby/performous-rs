use performous::charts::{
    initial_tempo, together,
    types::{Melody, Syllable, Voice},
};

fn note(text: &str, begin: f64, end: f64) -> Syllable {
    Syllable {
        begin,
        end,
        pitch: -12.0,
        previous: -9.0,
        kind: b':',
        text: text.into(),
    }
}

#[test]
fn repairs_are_single_pass_and_transpose_both_slide_endpoints() {
    let mut track = Voice {
        notes: vec![
            note("A", 0.0, 0.5),
            note("B", 0.125, 0.75),
            note("C", 0.25, 1.0),
            note("D", 0.75, 1.5),
            Syllable {
                kind: b'-',
                ..note("", 1.0, 2.0)
            },
        ],
        low: -12.0,
        high: 0.0,
    };
    let result = track
        .normalize(&[initial_tempo(120.0, 0.0).unwrap()])
        .unwrap();
    assert_eq!(track.notes.len(), 4);
    assert_eq!(track.notes[0].text, "A-B");
    assert_eq!(track.notes[0].end, 0.75);
    assert_eq!(track.notes[1].end, 0.625);
    assert_eq!(track.notes[2].end, 1.5);
    assert_eq!(track.notes[3].end, 1.0);
    assert_eq!(result.end, 1.0);
    assert_eq!(result.factor, 1.0 / (0.75 + 0.375 + 0.75));
    assert_eq!(result.shift, 24.0);
    assert_eq!(
        (track.notes[0].pitch, track.notes[0].previous),
        (12.0, 15.0)
    );
    assert_eq!((track.low, track.high), (12.0, 24.0));
    assert_eq!(result.corrections.len(), 2);
    assert!(result.corrections[0].join);
    assert!(!result.corrections[1].join);
}

#[test]
fn together_starts_with_first_track_and_skips_overlapping_syllables() {
    let melody = |notes| Melody {
        voice: Voice {
            notes,
            low: 20.0,
            high: 40.0,
        },
        sections: vec![],
    };
    let a = melody(vec![note("a", 1.0, 2.0), note("c", 4.0, 5.0)]);
    let b = melody(vec![
        note("early", 0.0, 1.0),
        note("b", 2.0, 4.0),
        note("tie", 4.0, 4.5),
    ]);
    let joined = together(&[a, b]);
    assert_eq!(
        joined
            .notes
            .iter()
            .map(|n| n.text.as_str())
            .collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
}

#[test]
fn malformed_overlap_fails_before_looking_up_missing_tempo() {
    let mut track = Voice {
        notes: vec![note("a", 1.0, 2.0), note("b", 1.5, 2.5)],
        ..Voice::default()
    };
    assert!(track.normalize(&[]).is_err());
    assert!(initial_tempo(0.0, 0.0).is_err());
    assert!(initial_tempo(f32::NAN, 0.0).is_err());
}
