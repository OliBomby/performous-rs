use performous::{audio, charts, charts::types::Metadata, dance, midi, vocals};
use vocals::types::{Note, Reading, Updates};

fn midi_bytes(track: &[u8]) -> Vec<u8> {
    let mut file = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    file.extend((track.len() as u32).to_be_bytes());
    file.extend(track);
    file
}

#[test]
fn midi_running_status_tempo_and_truncation() {
    let bytes = midi_bytes(&[
        0, 0x90, 60, 100, 96, 60, 0, 0, 0xff, 0x51, 3, 0x0f, 0x42, 0x40, 96, 0xff, 0x2f, 0,
    ]);
    for end in 0..bytes.len() {
        assert!(
            midi::parse(&bytes[..end]).is_err(),
            "accepted truncated file of {end} bytes"
        );
    }
    for end in 22..bytes.len() {
        assert!(midi::parse(&midi_bytes(&bytes[22..end])).is_err());
    }
    let file = midi::parse(&bytes).unwrap();
    assert_eq!(file.tracks[0].lanes[0].notes[0].end, 96);
    assert_eq!(file.seconds(96), 0.5);
    assert_eq!(file.seconds(192), 1.5);
}

#[test]
fn malformed_midi_cannot_expand_to_billions_of_beats() {
    let mut file = midi_bytes(&[0xff, 0xff, 0xff, 0x7f, 0xff, 0x2f, 0]);
    file[13] = 1;
    assert!(midi::parse(&file).is_err());
}

#[test]
fn invalid_midi_event_lengths_and_timing() {
    for data in [
        &[0, 60, 127][..],
        &[0, 0xff, 0x51, 3, 0, 0, 0, 0, 0xff, 0x2f, 0],
        &[0x80, 0x80, 0x80, 0x80, 0, 0xff, 0x2f, 0],
        &[0, 0xff, 1, 0xff, 0xff, 0xff, 0x7f],
    ] {
        assert!(midi::parse(&midi_bytes(data)).is_err());
    }
    let mut file = midi_bytes(&[0, 0xff, 0x2f, 0]);
    file[13] = 0;
    assert!(midi::parse(&file).is_err());
}

#[test]
fn ini_supports_rich_text_and_stops_at_the_next_section() {
    let data = " \t[SONG] # demo\r\nNAME= <b>One</b><BR /><Color=赤>夏</color>\r\nartist = <i>É</i>\n[other]\nname=overwritten";
    assert!(charts::is_ini(data));
    assert!(!charts::is_ini("[song]title"));
    let fields = charts::ini_fields(data, &mut 0);
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].key, "name");
    assert_eq!(fields[0].value, "One\n夏");
    assert_eq!(fields[1].value, "É");
    let text = format!("[song]\nname=<font={}>OK</font>", "a".repeat(90_000));
    assert_eq!(charts::ini_fields(&text, &mut 0)[0].value, "OK");
}

#[test]
fn stepmania_cross_measure_holds_stops_and_orphans() {
    let tempo = charts::types::Tempo {
        begin: 0.25,
        step: 0.125,
        tick: 0.0,
    };
    let header = "dance-single:\ndescription:\nHard:\n5:\n0:\n";
    let mut last = 0;
    let tracks = charts::steps(
        &format!("{header}200M\n0100,\n// comment\n3000\n00L0;"),
        std::slice::from_ref(&tempo),
        &mut 0,
        &mut last,
    )
    .unwrap();
    assert_eq!(last, 48);
    let arrows = &tracks[0].arrows;
    assert_eq!(arrows.len(), 4);
    assert_eq!((arrows[0].begin, arrows[0].end), (0.0, 2.25));
    assert_eq!(arrows[1].kind, b'M');
    assert_eq!(arrows[2].phase, 0.5);
    assert_eq!(arrows[3].begin, 3.25);
    assert!(charts::steps(&format!("{header}3000;"), &[tempo], &mut 0, &mut 0).is_err());
}

#[test]
fn ultrastar_relative_timing_tempo_and_whitespace() {
    let data = ": 2 2 8 first \r\n- 4 6\nB 8 60\n* 2 2 10  second\nE\ninvalid";
    let meta = Metadata {
        bpm: 120.0,
        gap: 0.5,
        relative: true,
        ..Default::default()
    };
    let result = charts::ultrastar(data, &mut 1, &meta).unwrap();
    let notes = &result.voices[&1].notes;
    assert_eq!(notes[0].text, "first ");
    assert_eq!((notes[1].begin, notes[1].end), (1.0, 1.0));
    assert_eq!((notes[2].begin, notes[2].end), (2.0, 2.5));
    assert_eq!(notes[2].text, " second");
}

#[test]
fn ultrastar_duets_and_invalid_rows() {
    let data = "P1\n: 0 2 9 a\nP 2\nR 4 3 10 b\nP3\nG 9 2 4 c\nE";
    let mut meta = Metadata {
        bpm: 120.0,
        ..Default::default()
    };
    let result = charts::ultrastar(data, &mut 0, &meta).unwrap();
    assert_eq!(result.voices[&1].notes.len(), 2);
    assert_eq!(result.voices[&2].notes.len(), 2);
    let mut duet = result.duet;
    assert_eq!(duet.notes.len(), 3);
    assert_eq!(duet.notes[2].text, "c");
    assert_eq!(result.overlaps, 0);
    // Five ordinary ticks plus two double-weight ticks at 120 BPM.
    let summary = duet.normalize(&result.tempos).unwrap();
    assert!((summary.factor - 8. / 9.).abs() < 1e-10);
    meta.relative = true;
    assert!(charts::ultrastar(data, &mut 0, &meta).is_err());
    meta.relative = false;
    for row in [
        ": -1 1 4",
        ": 5 4096 10",
        ": 1 3 NaN",
        "P",
        "P0",
        "P-1",
        "P99999999999",
        "B 20 0",
        "é 5 4",
        "#key:value",
    ] {
        assert!(charts::ultrastar(row, &mut 1, &meta).is_err(), "{row}");
    }
}

#[test]
fn ultrastar_player_change_restores_the_header_tempo_and_gap() {
    let meta = Metadata {
        bpm: 120.,
        gap: 0.5,
        ..Default::default()
    };
    let lyrics = charts::ultrastar("B 0 60\n: 4 2 9 a\nP2\n: 4 2 9 b\nE", &mut 1, &meta).unwrap();
    assert_eq!(lyrics.voices[&1].notes[0].begin, 1.5);
    assert_eq!(lyrics.voices[&2].notes[0].begin, 1.0);
}

#[test]
fn ultrastar_shared_break_follows_each_singers_last_note() {
    let meta = charts::txt_header(
        "#VERSION:1.1.0\n#BPM:120\n#P1:A\n#P2:B\n",
        &mut 0,
        true,
        false,
    )
    .unwrap();
    let body = "P1\n: 2 2 9 a\nP2\n: 4 3 10 b\nP3\n-\nG 9 2 4 c\nE";
    let lyrics = charts::ultrastar(body, &mut 0, &meta).unwrap();
    for (number, end) in [(1, 0.5), (2, 0.875)] {
        let notes = &lyrics.voices[&number].notes;
        assert_eq!(notes[1].kind, b'-', "singer {number} lost the shared break");
        assert_eq!((notes[1].begin, notes[1].end), (end, end));
        assert_eq!(notes[2].text, "c");
    }
}

#[test]
fn dance_search_finds_long_hold_after_future_tap() {
    let mut game = dance::new_dance(Vec::new());
    game.set_steps(vec![
        dance::types::Step {
            begin: 3.0,
            end: 3.0,
            panel: 0,
            ..Default::default()
        },
        dance::types::Step {
            begin: 1.0,
            end: 4.0,
            panel: 1,
            ..Default::default()
        },
    ]);
    game.input(1.0, u32::MAX, true, true);
    game.input(1.0, 1, true, true);
    assert!(game.steps()[1].hit);
    assert!(!game.pressed(u32::MAX));
    game.begin_frame(5.0);
    assert_eq!(game.score().points, 50.0);
}

#[test]
fn pitch_scoring_thresholds_and_stars() {
    let note = Note {
        begin: 0.0,
        end: 1.0,
        pitch: 69.0,
        kind: b'*',
    };
    assert_eq!(note.score(81.0, -0.5, 0.5, 2), 1.0);
    assert_eq!(note.power(70.0, 0), 0.5);
    assert_eq!(note.power(70.0, 1), 0.0);
    assert_eq!(note.power(69.5, 2), 0.0);
    let mut singer = vocals::new_singer(vec![note], 0.5);
    let feedback = singer.advance(0.0, 1.0, true, 69.0, 1);
    assert!(feedback.flash);
    assert_eq!(feedback.previous_line, 1.0);
    assert_eq!(feedback.score, 1.0);
    assert!(singer.lights()[0].star);
}

#[test]
fn perfect_vocals_finish_on_the_last_overlapping_tick() {
    let hit = Reading {
        detected: true,
        pitch: 69.,
        frequency: 440.,
        db: -20.,
    };
    for (end, ticks) in [(1., 100), (1.005, 101), (1.15, 115)] {
        let note = Note {
            begin: 0.,
            end,
            pitch: 69.,
            kind: b':',
        };
        let mut session = vocals::new_session();
        session.add(vec![note], 1. / end, end);
        for _ in 0..=ticks {
            session.record(&[hit], 1);
        }
        let mut updates = Updates::default();
        session.receive(&mut updates);
        assert_eq!(updates.frames.len(), ticks, "end {end}");
        let feedback = updates.frames.last().unwrap().feedback;
        assert!((feedback.score - 1.).abs() < 1e-12, "end {end}");
        assert!((feedback.previous_line - 1.).abs() < 1e-12, "end {end}");
        let light = updates.lights.last().unwrap();
        assert!(light.finished && light.star, "end {end}");
    }
}

#[test]
fn render_updates_are_delivered_once_in_tick_order() {
    let mut session = vocals::new_session();
    let n = Note {
        begin: 0.0,
        end: 0.1,
        pitch: 69.0,
        kind: b':',
    };
    for end in [0.1, 0.05, f64::NAN, -5.0] {
        session.add(vec![n], 10.0, end);
    }
    assert_eq!(session.delay(f64::NAN), 0.01);
    let reading = Reading {
        detected: true,
        pitch: 69.0,
        frequency: 440.0,
        db: -20.0,
    };
    let mut updates = Updates::default();
    let mut players = Vec::new();
    std::thread::scope(|s| {
        let handle = s.spawn(|| {
            for _ in 0..20 {
                session.record(&[reading; 4], 1);
            }
        });
        loop {
            let finished = handle.is_finished();
            session.receive(&mut updates);
            assert_eq!(updates.frames.len(), updates.lights.len());
            players.extend(updates.frames.iter().map(|f| f.player));
            if finished {
                break;
            }
            std::thread::yield_now();
        }
    });
    session.receive(&mut updates);
    assert!(updates.frames.is_empty());
    assert_eq!(players, [0, 1, 0, 1, 0, 1, 0, 1, 0, 1, 0, 0, 0, 0, 0]);
}

#[test]
fn sample_ring_wrap_and_overflow() {
    let input = audio::new_samples(4);
    let mut window = [0.0; 4];
    input.insert(&[1.0, 2.0, 3.0]);
    assert!(!input.read(&mut window));
    input.pop(2);
    input.insert(&[4.0, 5.0, 6.0]);
    assert!(input.read(&mut window));
    assert_eq!(window, [3.0, 4.0, 5.0, 6.0]);
    input.insert(&[7.0, 8.0, 9.0, 10.0, 11.0]);
    assert!(input.read(&mut window));
    assert_eq!(window, [8.0, 9.0, 10.0, 11.0]);
    input.pop(usize::MAX);
    assert_eq!(input.available(), 0);
}

#[test]
fn analyzer_handles_silence_low_sample_rates_and_odd_buffers() {
    for rate in [8000.0, 11025.0, 44100.0, 48000.0, 96000.0] {
        let mut analyzer = audio::new_analyzer(rate, 200);
        let input = audio::new_samples(2048);
        input.insert(&[0.0; 2048]);
        analyzer.process(&input);
        assert!(analyzer.tones().is_empty());
        assert_eq!(analyzer.peak(), f64::NEG_INFINITY);
        let mut monitor = audio::new_monitor(rate);
        let mut buffer = [0.5; 513];
        monitor.mix(&input, &mut buffer, rate);
        assert_eq!(buffer, [0.5; 513]);
    }
}

#[test]
fn midi_padding_oversized_chunks_and_skipped_event_data() {
    let events = [
        0, 0xf0, 4, 0, 1, 2, 3, 0, 0xff, 0x7f, 1, 0, 0, 0xff, 0x2f, 0, 0xab, 0xcd,
    ];
    let mut bytes = midi_bytes(&events);
    assert!(midi::parse(&bytes).is_ok());
    bytes[18..22].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(midi::parse(&bytes).is_err());
    let bad = midi_bytes(&[0, 0xf0, 0xff, 0xff, 0xff, 0x7f]);
    assert!(midi::parse(&bad).is_err());
}

#[test]
fn midi_instrument_arrangement_obeys_header_threshold_and_end_time() {
    let mut events = vec![];
    for _ in 0..4 {
        events.extend([0, 0x90, 60, 100, 48, 60, 0]);
    }
    events.extend([1, 0xff, 0x2f, 0]);
    let file = midi::parse(&midi_bytes(&events)).unwrap();
    assert!(file.tracks[0].playable());
    let result = file.arrangement(0.125);
    assert_eq!(result.beats, [0.125, 0.625, 1.125, 1.625]);
    assert_eq!(result.instruments.len(), 1);
    let instrument = &result.instruments[0];
    assert_eq!(instrument.name, "Guitar");
    assert_eq!(instrument.frets[0].notes.len(), 4);
    assert_eq!(instrument.frets[0].notes[3].end, 1.125);
    assert!(file.arrangement(-0.2).instruments.is_empty());
}

#[test]
fn ini_finds_song_after_unrelated_sections_and_long_comments() {
    for prefix in [
        "[other]\nname=Wrong\n".to_string(),
        format!(";{}\n", "x".repeat(1500)),
    ] {
        let text =
            format!("{prefix}[sONg] ; chart\nname=Right\nartist=Band\n[extra]\nartist=Wrong");
        assert_eq!(
            charts::format(text.as_bytes(), &text),
            Ok(charts::types::Format::Ini)
        );
        let header = charts::ini_header(&text, &mut 0).unwrap();
        assert_eq!(header.title, "Right");
        assert_eq!(header.artist, "Band");
    }
}
