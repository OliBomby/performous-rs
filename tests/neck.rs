use performous::guitar::{
    self,
    types::{Lane, Span},
};

#[test]
fn visibility_clips_sustains_and_hides_fills() {
    let mut game = guitar::Guitar::new(guitar::Mode {
        big_rock_ending: true,
        ..Default::default()
    });
    assert!(game.select(
        &[
            Lane {
                pitch: 96,
                notes: vec![
                    Span {
                        begin: 1.0,
                        end: 5.0
                    },
                    Span {
                        begin: 3.0,
                        end: 3.0
                    }
                ]
            },
            Lane {
                pitch: 97,
                notes: vec![
                    Span {
                        begin: 1.0,
                        end: 1.0
                    },
                    Span {
                        begin: 3.2,
                        end: 3.3
                    }
                ]
            },
            Lane {
                pitch: 124,
                notes: vec![Span {
                    begin: 3.0,
                    end: 4.0
                }]
            },
        ],
        4
    ));
    let mut out = vec![];
    game.begin_frame(0.0);
    game.visible(0.0, &mut out);
    assert_eq!(out.len(), 2);
    assert_eq!((out[0].fret, out[1].fret), (0, 1));
    assert!(
        out.iter()
            .all(|note| note.begin == 1.0 && note.end == 1.5 && note.release.is_nan())
    );
    game.begin_frame(2.0);
    game.visible(2.0, &mut out);
    assert_eq!(out.len(), 2);
    assert!(out.iter().all(|note| note.chord == 0));
    game.visible(f64::NAN, &mut out);
    assert!(out.is_empty());
}

#[test]
fn tail_glow_and_release() {
    let mut out = vec![];
    let tap = guitar::head(-0.05, 0.0, true, 0.25, f64::NAN);
    assert!(!tap.sustain);
    assert_eq!(
        (tap.scale, tap.alpha, tap.y),
        (0.75, 0.75, guitar::fret_y(0.0))
    );
    let held = guitar::head(-0.25, 1.0, true, 0.0, f64::NAN);
    assert!(held.sustain);
    assert_eq!(held.cap, guitar::fret_y(0.0));
    let released = guitar::head(-0.25, 1.0, true, 0.0, -0.1);
    assert_eq!(released.cap, guitar::fret_y(-0.1));
    guitar::tail(&held, false, 0.0, 0.1, &mut out);
    assert_eq!(out[0].texture, 1.0);
    assert_eq!(out.last().unwrap().texture, 0.0);
    assert!(out.iter().all(|row| !row.shake));
    guitar::tail(&held, true, 12.5, 0.5, &mut out);
    assert!(!out[0].shake);
    assert!(out[1].shake);
    assert!(!out.last().unwrap().shake);
    assert_eq!(out.last().unwrap().y, held.end);
}

#[test]
fn cropped_neck_and_drum_fill() {
    let mut beats = vec![];
    guitar::neck_beats(1.0, &[0.0, 1.0, 2.0, 3.0, 4.0], &mut beats);
    assert_eq!(beats.len(), 4);
    let last = beats.last().unwrap();
    assert_eq!(
        (last.y, last.texture, last.alpha, last.time),
        (-25.0, -1.25, 0.0, 2.0)
    );
    let mut rows = vec![];
    guitar::fill_strip(0.0, 3.0, &mut rows);
    let end = rows.last().unwrap();
    assert_eq!((end.y, end.texture), (-25.0, 0.25));
    guitar::fill_strip(0.0, 0.05, &mut rows);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].texture, 0.0);
    guitar::fill_strip(-1e30, 3.0, &mut rows);
    assert!(rows.len() < 66000);
}
