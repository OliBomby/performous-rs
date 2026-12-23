use performous::scores::{
    self,
    types::{Award, Category, Entry, Filter},
};
use performous::{input::types::DevType, vocals::types::StarColor};

fn entry(score: u32, player: u32) -> Entry {
    Entry {
        score,
        player,
        song: 0,
        level: 1,
        track: "vocals".into(),
        timestamp: 0,
    }
}

#[test]
fn top_sixteen_controls_admission_without_discarding_history() {
    let mut scores = scores::History::default();
    for player in 0..16 {
        scores.insert(entry(5000, player), 2000).unwrap();
    }
    assert!(!scores.qualifies(5000, 0, 1, "vocals", 2000).unwrap());
    assert!(scores.qualifies(5000, 0, 1, "Vocals", 2000).unwrap());
    assert!(scores.qualifies(5000, 0, 2, "vocals", 2000).unwrap());
    assert!(scores.qualifies(5000, 1, 1, "vocals", 2000).unwrap());
    scores.insert(entry(5000, 16), 2000).unwrap();
    scores.insert(entry(5001, 17), 2000).unwrap();
    assert_eq!(scores.entries().len(), 17);
    assert_eq!(scores.for_song(0, 1)[0], 16);
    assert_eq!(scores.for_song(0, 1)[16], 15);
    assert_eq!(scores.top(0, 1), 5001);
    assert_eq!(scores.top(0, 2), 0);
    let mut loaded = scores::History::default();
    loaded.restore(scores.saved_scores()).unwrap();
    assert_eq!(loaded.saved_scores(), scores.saved_scores());
    assert!(scores.insert(entry(u32::MAX, 0), 0).is_err());
}

#[test]
fn global_order_and_optional_query_fields() {
    let mut history = scores::History::default();
    for (song, player, score) in [(0, 1, 5000), (1, 0, 7000), (1, 1, 5000), (2, 1, 9000)] {
        history
            .insert(
                Entry {
                    song,
                    ..entry(score, player)
                },
                0,
            )
            .unwrap();
    }
    assert_eq!(history.sorted(), [3, 1, 0, 2]);
    let mut filter = Filter {
        level: 1,
        by_player: true,
        player: 1,
        ..Default::default()
    };
    assert_eq!(history.query(filter, "vocals"), [3, 0, 2]);
    filter.maximum = 2;
    assert_eq!(history.query(filter, ""), [3, 0]);
    filter.by_song = true;
    assert_eq!(history.query(filter, ""), [0]);
    filter.maximum = 1;
    assert_eq!(history.query(filter, ""), [0]);
}

#[test]
fn awards_use_strict_thresholds_and_the_first_winner_of_a_tie() {
    for (category, score, expected) in [
        (Category::Singing, 499, Award::NoPlayer),
        (Category::Singing, 500, Award::ToneDeaf),
        (Category::Dancing, 99, Award::NoPlayer),
        (Category::Dancing, 100, Award::Loser),
        (Category::Band, 2000, Award::ToneDeaf),
        (Category::Dancing, 2001, Award::Amateur),
        (Category::Band, 4000, Award::Amateur),
        (Category::Singing, 4001, Award::RisingStar),
        (Category::Dancing, 6000, Award::RisingStar),
        (Category::Singing, 6001, Award::LeadSinger),
        (Category::Dancing, 8000, Award::Hoofer),
        (Category::Band, 8000, Award::Rocker),
        (Category::Singing, 8001, Award::HitSinger),
        (Category::Dancing, 8001, Award::Maniac),
        (Category::Band, 10000, Award::Virtuoso),
    ] {
        let mut board = scores::Board::default();
        match category {
            Category::Singing => board.singer(score, BLUE),
            Category::Dancing => {
                board.instrument(score, DevType::DancePad, "Dance".into(), "Dance")
            }
            Category::Band => board.instrument(score, DevType::Guitar, "Guitar".into(), "Guitar"),
        }
        assert_eq!(board.rank(), expected);
    }
    let mut board = scores::Board::default();
    assert_eq!(board.rank(), Award::NoPlayer);
    board.instrument(4000, DevType::DancePad, "Dance".into(), "Dance");
    board.singer(8100, BLUE);
    board.instrument(8100, DevType::Guitar, "Bass Hard".into(), "Bass");
    board.instrument(0, DevType::Drums, "Drums".into(), "Drums");
    assert_eq!(board.rank(), Award::HitSinger);
    let rows = board.rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].category, Category::Singing);
    assert_eq!(rows[1].category, Category::Band);
    assert_eq!(rows[2].category, Category::Dancing);
    assert_eq!(scores::bar(5000, 0, 1).fraction, 0.5);
    assert_eq!(scores::bar(5000, 0, 1).x, 0.0);
    assert_eq!(scores::bar(5000, 0, 3).x, -scores::bar(5000, 2, 3).x);
}

#[test]
fn browser_reuses_track_groups_until_a_score_for_that_chart_changes() {
    let mut history = scores::History::default();
    history.insert(entry(7000, 3), 0).unwrap();
    {
        let first = history.panel(0, 1);
        let second = history.panel(0, 1);
        assert!(std::ptr::eq(first, second));
        assert!(first[0].first && first[0].last);
    }
    history.insert(entry(8500, 4), 0).unwrap();
    let rows = history.panel(0, 1);
    assert_eq!(rows.len(), 2);
    assert!(rows[0].first && !rows[0].last);
    assert!(!rows[1].first && rows[1].last);
    assert_eq!(history.entries()[rows[0].index].player, 4);
}

#[test]
fn browser_groups_eight_tracks_without_limiting_players_or_reordering_ties() {
    let mut history = scores::History::default();
    for (track, score, player) in [
        ("Vocals", 5000, 3),
        ("Bass", 3000, 4),
        ("Vocals", 9000, 7),
        ("Vocals", 5000, 2),
    ] {
        history
            .insert(
                Entry {
                    track: track.into(),
                    timestamp: if player == 7 { 123 } else { 0 },
                    ..entry(score, player)
                },
                0,
            )
            .unwrap();
    }
    let mut text = String::new();
    for line in history.panel(0, 1) {
        let item = &history.entries()[line.index];
        line.append(
            &mut text,
            item,
            &format!("{:>10}", item.score),
            item.player == 7,
            "Zoë 夏",
            "10:30  25 Dec",
        );
    }
    assert_eq!(
        text,
        "Bass:\n      3000\tUnknown player ID: 4\n\nVocals:\n      9000\tZoë 夏 \t10:30\t\t25\tDec\n      5000\tUnknown player ID: 3\n      5000\tUnknown player ID: 2\n\n"
    );
    for i in 1..=7 {
        history
            .insert(
                Entry {
                    track: format!("Guitar {i}"),
                    ..entry(6000, 1)
                },
                0,
            )
            .unwrap();
    }
    let rows = history.panel(0, 1);
    assert_eq!(rows.len(), 8);
    assert_eq!(history.entries()[rows[7].index].track, "Guitar 7");
    assert!(history.panel(0, 2).is_empty());
}

const BLUE: StarColor = StarColor {
    r: 0.,
    g: 0.,
    b: 1.,
    a: 0.25,
};

#[test]
fn results_keep_the_visible_track_and_the_difficulty_until_player_entry() {
    let mut board = scores::Board::default();
    board.singer(5000, BLUE);
    board.instrument(5000, DevType::Guitar, "Bass Expert".into(), "Bass");
    board.instrument(700, DevType::Drums, "Drums Easy".into(), "Drums");
    board.instrument(600, DevType::Guitar, "Guitar Easy".into(), "Guitar");
    assert_eq!(board.rank(), Award::RisingStar);
    let rows = board.rows();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].track, "Vocals");
    assert_eq!(rows[0].label, "vocals");
    assert_eq!(rows[0].text, "5000");
    assert_eq!(rows[0].color, StarColor { a: 1., ..BLUE });
    assert_eq!(rows[0].bar.fraction, 0.5);
    assert_eq!(rows[0].bar.x, -rows[3].bar.x);
    assert_eq!(
        rows[1].color,
        StarColor {
            r: 0.5,
            g: 0.3,
            b: 0.1,
            a: 1.
        }
    );
    assert_eq!(
        rows[2].color,
        StarColor {
            r: 0.1,
            g: 0.1,
            b: 0.1,
            a: 1.
        }
    );
    assert_eq!(
        rows[3].color,
        StarColor {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.
        }
    );
    board.advance();
    assert_eq!(board.rows()[0].label, "Bass");
    assert_eq!(board.rows()[0].track, "Bass Expert");
    for _ in 0..4 {
        board.advance();
    }
    assert!(board.rows().is_empty());
    board.clear();
    board.singer(8100, BLUE);
    assert_eq!(board.rank(), Award::HitSinger);
    assert_eq!(board.rows().len(), 1);
    assert_eq!(board.rows()[0].bar.x, 0.);
}

#[test]
fn score_history_preserves_join_order_with_a_query_limit() {
    let mut scores = scores::History::default();
    for (score, player, level, track) in [
        (5000, 1, 0, "Vocals"),
        (6000, 3, 0, "Bass"),
        (5000, 2, 0, "Vocals"),
        (9000, 1, 1, "Vocals"),
    ] {
        scores
            .insert(
                Entry {
                    level,
                    track: track.into(),
                    ..entry(score, player)
                },
                2000,
            )
            .unwrap();
    }
    assert!(scores.for_song(1, 0).is_empty());
    assert_eq!(scores.top(0, 0), 6000);
    let all: Vec<_> = scores
        .for_song(0, 0)
        .iter()
        .map(|&i| scores.entries()[i].player)
        .collect();
    assert_eq!(all, [3, 1, 2]);
    let filter = Filter {
        by_player: true,
        player: 1,
        by_song: true,
        ..Default::default()
    };
    assert_eq!(scores.query(filter, "Vocals"), [0]);
    assert_eq!(scores.query(Filter::default(), ""), [1, 0, 2]);
    assert_eq!(
        scores.query(
            Filter {
                maximum: 1,
                ..Default::default()
            },
            ""
        ),
        [1]
    );
    assert_eq!(
        scores.query(
            Filter {
                by_song: true,
                maximum: 3,
                ..Default::default()
            },
            ""
        ),
        [1, 0, 2]
    );
}

#[test]
fn stored_score_fields_survive_xml_round_trip() {
    use performous::database::{decode, types::Records};
    let mut scores = scores::History::default();
    scores
        .insert(
            Entry {
                song: 12,
                level: 0,
                timestamp: 4567,
                track: "夏 & Rock".into(),
                ..entry(3000, 42)
            },
            2000,
        )
        .unwrap();
    scores
        .insert(
            Entry {
                song: 12,
                level: 0,
                track: "Vocals".into(),
                ..entry(2000, 2)
            },
            2000,
        )
        .unwrap();
    let records = Records {
        scores: scores.saved_scores(),
        ..Default::default()
    };
    let decoded = decode(&records.xml().unwrap()).unwrap();
    let mut loaded = scores::History::default();
    loaded.restore(decoded.scores).unwrap();
    assert_eq!(loaded.for_song(12, 0), [0, 1]);
    assert_eq!(loaded.entries(), records.scores);
}

#[test]
fn invalid_and_below_minimum_results_are_not_stored() {
    let mut scores = scores::History::default();
    assert!(scores.insert(entry(10001, 1), 2000).is_err());
    assert!(
        scores
            .insert(
                Entry {
                    track: String::new(),
                    ..entry(5000, 1)
                },
                2000
            )
            .is_err()
    );
    scores.insert(entry(1999, 1), 2000).unwrap();
    assert!(scores.entries().is_empty());
}

#[test]
fn ranking_and_saving_use_the_same_difficulty_and_player() {
    let mut history = scores::History::default();
    let mut board = scores::Board::default();
    board.instrument(5000, DevType::Guitar, "Bass Hard".into(), "Bass");
    board.instrument(5000, DevType::Guitar, "Bass Easy".into(), "Bass");
    board.rank();
    let hard = &board.rows()[0];
    assert!(!hard.eligible(&history, 12, 1, 5001).unwrap());
    for id in 1..=16 {
        assert!(hard.eligible(&history, 12, 1, 2000).unwrap());
        hard.record(&mut history, id, 12, 1, 2000).unwrap();
    }
    assert!(!hard.eligible(&history, 12, 1, 2000).unwrap());
    hard.record(&mut history, 17, 12, 1, 2000).unwrap();
    assert_eq!(history.entries().len(), 16);
    assert!(hard.eligible(&history, 12, 0, 2000).unwrap());
    board.advance();
    let easy = &board.rows()[0];
    assert!(easy.eligible(&history, 12, 1, 2000).unwrap());
    easy.record(&mut history, 42, 12, 1, 2000).unwrap();
    let entry = &history.entries()[16];
    assert_eq!(entry.player, 42);
    assert_eq!(entry.track, "Bass Easy");
    assert_eq!(entry.score, 5000);
    assert!(entry.timestamp > 0);
    assert_eq!(history.for_song(12, 1).len(), 17);
}

#[test]
fn scorebook_keeps_the_first_profile_and_rechecks_after_each_award() {
    let mut book = scores::Book::new("unused");
    let mut board = scores::Board::default();
    assert!(!book.seek_eligible(&mut board, 0, 1, 2000).unwrap());
    board.singer(5000, BLUE);
    board.rank();
    assert!(book.seek_eligible(&mut board, 0, 1, 2000).unwrap());
    assert!(!book.credit(&board, 0, 1, 2000).unwrap());
    let profiles = book.players();
    profiles.add("Singer".into(), String::new(), true, 12);
    profiles.add("Singer".into(), String::new(), true, 2);
    profiles.show_all();
    profiles.advance(1);
    for _ in 0..16 {
        assert!(book.credit(&board, 0, 1, 2000).unwrap());
    }
    assert_eq!(book.top(0, 1), 5000);
    assert_eq!(book.score_count(0, 1), 16);
    assert_eq!(book.score_count(0, 2), 0);
    assert!(book.seek_eligible(&mut board, 0, 2, 2000).unwrap());
    assert!(!book.seek_eligible(&mut board, 0, 1, 2000).unwrap());
    let rows = book.snapshot();
    assert!(rows.scores.iter().all(|row| row.player == 2));
}

#[test]
fn starting_vocals_preserves_results_until_a_microphone_has_a_track() {
    use performous::{
        charts::vocal_parts,
        devices::types::{Mic, Routing},
        playback::{capture, inputs, output, singers},
        sing::{stage, types::VoiceLabels},
    };
    let mut scene = stage();
    let mut singers = singers();
    let mut board = scores::Board::default();
    board.singer(5000, BLUE);
    let mut inputs = inputs();
    let output = output();
    let parts = vocal_parts(1);
    assert!(scene.choose_parts(0, &parts, VoiceLabels::default()));
    let voices = singers.select_parts(&mut scene, &parts);
    assert_eq!(voices.layout_names, "DummyTrack0");
    board
        .start_vocals(&mut singers, &inputs, &parts, &voices, &output)
        .unwrap();
    assert_eq!(board.rows().len(), 1);
    inputs
        .connect(
            &mut capture(1),
            0,
            48000.,
            &Routing {
                playback: false,
                mics: vec![Mic {
                    channel: 0,
                    name: "blue".into(),
                }],
            },
        )
        .unwrap();
    let empty = vocal_parts(0);
    assert!(scene.choose_parts(1, &empty, VoiceLabels::default()));
    let voices = singers.select_parts(&mut scene, &empty);
    assert!(voices.layout_names.is_empty());
    board
        .start_vocals(&mut singers, &inputs, &empty, &voices, &output)
        .unwrap();
    assert_eq!(board.rows().len(), 1);
    assert!(scene.choose_parts(1, &parts, VoiceLabels::default()));
    let voices = singers.select_parts(&mut scene, &parts);
    board
        .start_vocals(&mut singers, &inputs, &parts, &voices, &output)
        .unwrap();
    assert!(board.rows().is_empty());
    assert_eq!(singers.wave_order(), &[0]);
    board.finish_vocals(&mut singers);
    singers.select_parts(&mut scene, &parts);
    assert!(singers.wave_order().is_empty());
}

#[test]
fn result_columns_leave_space_between_labels_and_scores() {
    use performous::textures::layout;
    for count in [2, 3, 4, 6, 8] {
        let left = scores::bar(9997, 0, count);
        let right = scores::bar(9985, 1, count);
        // The default theme's "vocals" is about 150 pixels wide at 960 x 540.
        let mut label = layout(3.75);
        left.place_label(&mut label);
        if count == 2 {
            assert_eq!(label.height, 0.042);
        }
        let mut score = layout(3.);
        left.place_score(&mut score);
        for width in [label.width, score.width] {
            assert!(width < right.x - left.x, "overlap with {count} performers");
        }
    }
}

#[test]
fn score_rows_keep_the_bar_and_both_labels_on_the_same_axis() {
    use performous::textures::{layout, types::Anchor};
    let row = scores::bar(7000, 1, 3);
    let mut bar = layout(0.5);
    let mut label = layout(2.5);
    row.place_bar(&mut bar);
    row.place_score(&mut label);
    assert_eq!(bar.x, row.x);
    assert_eq!(bar.vertical, Anchor::End);
    assert_eq!(bar.y, 0.2);
    assert_eq!((bar.width, bar.height), (0.09, 0.18));
    assert_eq!(label.vertical, Anchor::Start);
    assert_eq!((label.x, label.y, label.height), (bar.x, 0.24, 0.042));
    row.place_label(&mut label);
    assert_eq!((label.x, label.y, label.height), (bar.x, 0.20, 0.042));
}

#[test]
fn submitting_without_a_player_keeps_the_score_for_retry() {
    let mut book = scores::Book::new("unused");
    let mut board = scores::Board::default();
    let mut entry = performous::profiles::score_entry();
    board.singer(9995, BLUE);
    board.rank();
    assert!(book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
    assert_eq!(board.rows()[0].score, 9995);
    assert_eq!(book.score_count(12, 1), 0);
    book.players().add("Red".into(), String::new(), false, 0);
    book.players().show_all();
    assert!(!book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
    assert_eq!(book.top(12, 1), 9995);
}

#[test]
fn submitting_rechecks_the_next_score_after_the_last_slot_is_taken() {
    let mut book = scores::Book::new("unused");
    let mut board = scores::Board::default();
    let mut entry = performous::profiles::score_entry();
    book.players().add("Mika".into(), String::new(), true, 7);
    book.players().show_all();
    board.singer(5000, BLUE);
    for _ in 0..15 {
        assert!(book.credit(&board, 12, 1, 2000).unwrap());
    }
    board.singer(5000, BLUE);
    board.singer(5000, BLUE);
    board.rank();
    entry.edit(b"Mi", false);
    assert!(!book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
    assert_eq!(book.score_count(12, 1), 16);
    assert!(board.rows().is_empty());
    assert_eq!(entry.search(), "Mi");
}

#[test]
fn submitting_clears_the_filter_only_for_another_qualifying_result() {
    let mut book = scores::Book::new("unused");
    let mut board = scores::Board::default();
    let mut entry = performous::profiles::score_entry();
    assert!(!book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
    for (id, name) in [(7, "Mika"), (9, "Ben")] {
        book.players().add(name.into(), String::new(), true, id);
    }
    book.players().apply_filter(&[1]);
    assert_eq!(book.player_count(), 2);
    entry.edit(b"Ben", false);
    board.singer(9000, BLUE);
    board.instrument(4000, DevType::Guitar, "Bass Hard".into(), "Bass");
    board.rank();
    assert!(book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
    assert_eq!(entry.search(), "");
    assert_eq!(book.players().current_name(), "Ben");
    assert_eq!(book.players().count(), 2);
    assert_eq!(board.rows()[0].score, 4000);
    assert!(!book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
    assert!(board.rows().is_empty());
    assert_eq!(book.score_count(12, 1), 2);
}

#[test]
fn a_full_vocal_leaderboard_cannot_block_a_bass_score() {
    for previous_scores in [15, 16] {
        let mut book = scores::Book::new("unused");
        let mut board = scores::Board::default();
        let mut entry = performous::profiles::score_entry();
        book.players().add("Mika".into(), String::new(), true, 7);
        book.players().show_all();
        board.singer(9500, BLUE);
        for _ in 0..previous_scores {
            assert!(book.credit(&board, 12, 1, 2000).unwrap());
        }
        board.clear();
        board.singer(9000, BLUE);
        board.singer(8500, BLUE);
        board.instrument(7000, DevType::Guitar, "Bass Hard".into(), "Bass");
        board.rank();

        assert!(book.seek_eligible(&mut board, 12, 1, 2000).unwrap());
        if previous_scores == 15 {
            assert_eq!(board.rows()[0].score, 9000);
            assert!(book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
        }
        assert_eq!(board.rows()[0].track, "Bass Hard");
        assert!(!book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
        assert_eq!(book.score_count(12, 1), 17);
        assert!(
            book.snapshot()
                .scores
                .iter()
                .any(|row| row.track == "Bass Hard" && row.score == 7000)
        );
    }
}
