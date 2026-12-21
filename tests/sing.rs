use performous::{
    input::{
        self,
        types::{DevType, NavButton},
    },
    sing::{types::*, *},
};

#[test]
fn phase_observes_exact_note_ends_breaks_and_menu_guard() {
    let mut scene = stage();
    assert_eq!(scene.phase(12.0, false), Phase::Normal);
    scene.set_notes(vec![
        Span {
            begin: 5.0,
            end: 6.0,
        },
        Span {
            begin: 11.0,
            end: 12.0,
        },
    ]);
    for (time, expected) in [
        (0.99, Phase::Break),
        (1.0, Phase::Normal),
        (6.0, Phase::Normal),
        (6.0001, Phase::Break),
        (7.0, Phase::Normal),
        (12.0, Phase::Normal),
        (12.01, Phase::Finished),
    ] {
        assert_eq!(scene.phase(time, false), expected);
        assert_eq!(scene.phase(time, true), Phase::Normal);
    }
    assert_eq!(skip(-1.0, &[]), 0.0);
    assert_eq!(skip(6.1, &[f64::NAN, 15.0, 11.0]), 8.0 - 6.1);
    assert!(skip(6.1, &[6.1, 10.0]).is_nan());
    assert!(skip(6.1, &[f64::INFINITY]).is_nan());
    scene.set_notes(vec![]);
    assert_eq!(scene.phase(0.0, false), Phase::Finished);
    scene.reset();
    assert_eq!(scene.phase(0.0, false), Phase::Normal);
}

#[test]
fn menu_and_gameplay_have_distinct_input_priority() {
    let mut scene = stage();
    let mut p = Playback {
        menu: true,
        playing: true,
        ..Default::default()
    };
    use performous::charts::{vocal_part, vocal_parts};
    let mut tracks = vocal_parts(0);
    tracks.insert(vocal_part("Player1", "Sun"));
    tracks.insert(vocal_part("Player2", "Moon"));
    scene.choose_parts(2, &tracks, VoiceLabels::default());
    assert_eq!(scene.navigation(p, NavButton::DOWN, false), Command::Next);
    assert_eq!(scene.cursor(), 1);
    assert_eq!(
        scene.navigation(p, NavButton::LEFT, false),
        Command::Decrease
    );
    assert_eq!(
        scene.navigation(p, NavButton::RIGHT, false),
        Command::Select
    );
    assert_eq!(scene.navigation(p, NavButton::CANCEL, true), Command::Last);
    assert_eq!(scene.cursor(), 4);
    assert_eq!(
        scene.navigation(p, NavButton::LEFT, false),
        Command::Previous
    );
    assert_eq!(scene.cursor(), 3);
    let mut cmd = |p, nav, inst| scene.navigation(p, nav, inst);
    p.menu = false;
    assert_eq!(cmd(p, NavButton::CANCEL, false), Command::Playlist);
    p.autoplay = true;
    assert_eq!(cmd(p, NavButton::CANCEL, false), Command::Songs);
    p.time = 1.0;
    assert_eq!(cmd(p, NavButton::CANCEL, false), Command::Open);
    assert_eq!(cmd(p, NavButton::CANCEL, true), Command::Ignore);
    assert_eq!(cmd(p, NavButton::START, false), Command::Start);
    p.results = true;
    assert_eq!(cmd(p, NavButton::START, false), Command::Fade);
    assert_eq!(cmd(p, NavButton::START, false), Command::Advance);
}

#[test]
fn results_use_instrument_tail_and_wait_for_fade() {
    let mut scene = stage();
    let mut p = Playback {
        time: 7.0,
        playing: true,
        ..Default::default()
    };
    let mut g = Grading {
        length: 10.0,
        ..Default::default()
    };
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Grade);
    g.controllers = true;
    g.has_tracks = true;
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Continue);
    p.time = 9.81;
    assert_eq!(scene.outcome(p, g, Phase::Normal), Outcome::Continue);
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Grade);
    p.results = true;
    g.timeout = true;
    g.empty = true;
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Continue);
    g.empty = false;
    p.paused = true;
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Draw);
    p.paused = false;
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Fade);
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Draw);
    p.playing = false;
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Advance);
    g.karaoke = true;
    g.controllers = false;
    assert_eq!(scene.outcome(p, g, Phase::Finished), Outcome::Playlist);
}

#[test]
fn join_rules_distinguish_hints_modifiers_and_dance_seeking() {
    let tracks = Tracks {
        guitars: true,
        dance: true,
        drums: false,
    };
    assert!(tracks.participates(DevType::GUITAR));
    assert!(!tracks.participates(DevType::DRUMS));
    let accepted = join(DevType::GUITAR, input::GUITAR_GREEN, Join::Ignore);
    assert_eq!(accepted, Join::Accept);
    assert_eq!(
        join(DevType::GUITAR, input::GUITAR_GODMODE, accepted),
        accepted
    );
    let hint = join(DevType::GUITAR, input::GUITAR_RED, accepted);
    assert_eq!(join(DevType::GUITAR, input::GUITAR_GREEN, hint), Join::Hint);
    assert_eq!(
        join(DevType::DANCEPAD, input::DANCEPAD_UP, Join::Ignore),
        Join::Accept
    );
    assert_eq!(shortcut(80, false, true), Shortcut::Ignore);
    assert_eq!(shortcut(80, false, false), Shortcut::Backward);
    assert_eq!(shortcut(79, false, true), Shortcut::Forward);
    assert_eq!(shortcut(21, true, false), Shortcut::Reload);
}

#[test]
fn timer_handles_loading_and_prompts_switch_after_display() {
    let loading = timer(f64::NAN, f64::NAN);
    assert_eq!((loading.seconds, loading.progress), (0, 0.0));
    assert!(!loading.ready);
    assert!(!timer(1.0, f64::NAN).ready);
    assert!(timer(0.0, 30.0).ready);
    assert_eq!(timer(2.99, 15.0).seconds, 2);
    assert_eq!(timer(11.0, 10.0).progress, 1.0);
    let mut scene = stage();
    let first = scene.caption(Phase::Finished, false, true, true, true);
    assert_eq!(first.prompt, Prompt::Grading);
    assert!(first.restart_timer);
    assert_eq!(
        scene
            .caption(Phase::Finished, false, true, true, false)
            .prompt,
        Prompt::Autoplay
    );
    assert_eq!(
        scene.caption(Phase::Break, true, true, true, true).prompt,
        Prompt::Skip
    );
    assert_eq!(
        scene
            .caption(Phase::Finished, true, false, true, true)
            .prompt,
        Prompt::None
    );
}

#[test]
fn voice_menu_alternates_and_combined_mode_keeps_one_selector() {
    assert_eq!(voice_menu(0, 1, true).defaults, [Voice::Default]);
    let duet = voice_menu(3, 3, true);
    assert!(duet.choose_mode && !duet.start);
    assert_eq!(duet.defaults, [Voice::Lead, Voice::Second, Voice::Lead]);
    let shared = voice_menu(3, 3, false);
    assert!(shared.choose_mode);
    assert_eq!(shared.defaults, [Voice::Together]);
    assert!(voice_menu(1, 0, true).start);
    assert!(!voice_menu(1, 2, true).choose_mode);
}

#[test]
fn each_mic_scores_but_shared_tracks_draw_only_once_in_player_order() {
    let duet = voices(&[2, 0, 2, 1], true, 3);
    assert_eq!(duet.selected, [2, 0, 2, 1]);
    assert_eq!(duet.visible, [2, 0, 1]);
    assert!(duet.combined);
    let same = voices(&[2, 1, 1], false, 3);
    assert_eq!(same.selected, [2, 2, 2]);
    assert_eq!(same.visible, [2]);
    assert!(!same.combined);
    assert!(!voices(&[1, 1], true, 2).combined);
    assert_eq!(voices(&[], true, 2).visible, [0]);
    assert!(voices(&[], true, 0).visible.is_empty());
}

#[test]
fn backdrop_fill_precedes_video_and_borders_use_the_rendered_aspect() {
    let background = backdrop(true, 1.33, true);
    assert!(!background.fill);
    assert_eq!(background.border(0.0), 0.5 / 1.33 + 0.2);
    assert_eq!(background.border(1.7), 0.5 / 1.7 + 0.2);
    assert_eq!(background.border(5.0), 0.5 / 2.35 + 0.2);
    assert!(backdrop(true, 1.5, true).fill);
    assert!(!backdrop(true, 2.35, false).fill);
    assert!(backdrop(true, 2.36, false).fill);
    assert_eq!(backdrop(false, 0.0, false).border(0.0), 0.5 / 2.35 + 0.2);
}

#[test]
fn stream_commands_use_the_frame_start_tracks_before_inserting_instrumental() {
    use performous::library::types::Music;
    let mut scene = stage();
    let mut music = Music::default();
    music.set_track("background", b"song.ogg");
    scene.instrument("Musik", 0.1, 0.8);
    scene.translate_stem("background", "Musik".into());
    let first = scene.band_mix(&mut music, false);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].name.as_ref(), "background");
    assert_eq!(first[0].volume, 0.333);
    assert_eq!(first[0].bend, Some(0.8));
    assert_eq!(music.stems.len(), 2);
    let second = scene.band_mix(&mut music, false);
    assert_eq!(second[0].name.as_ref(), "Instrumental");
    assert_eq!(second[0].volume, 0.);
    assert_eq!(second[1].volume, 0.1);
    assert!(scene.vocal_mix(&mut music, false).is_empty());
    music.set_track("Instrumental", b"inst.ogg");
    let vocal = scene.vocal_mix(&mut music, true);
    assert_eq!(
        vocal.iter().map(|s| s.name.as_ref()).collect::<Vec<_>>(),
        ["background", "Instrumental", "Vocals"]
    );
    assert_eq!(
        vocal.iter().map(|s| s.volume).collect::<Vec<_>>(),
        [0., 1., 0.]
    );
}

#[test]
fn instrument_mix_reuses_names_and_commands_across_steady_frames() {
    use performous::library::types::Music;
    let mut scene = stage();
    let mut music = Music::default();
    music.set_track("Guitar", b"guitar.ogg");
    scene.instrument("Guitar", 0.125, 0.5);
    let first = scene.band_mix(&mut music, false);
    let pointer = first.as_ptr();
    let name = first[0].name.as_ptr();
    assert_eq!(first[0].volume, 0.333);
    scene.begin_mix();
    let second = scene.band_mix(&mut music, false);
    assert_eq!((second[0].volume, second[0].bend), (1., None));
    assert_eq!(second.as_ptr(), pointer);
    assert_eq!(second[0].name.as_ptr(), name);
}

#[test]
fn startup_blocks_input_until_the_menu_and_recovers_after_a_failed_load() {
    use performous::{charts::cached_dance, library::empty_chart};
    let mut scene = stage();
    let mut chart = empty_chart(0);
    assert!(!scene.ready());
    scene.start();
    for (step, progress) in [
        (Loading::Camera, 0.1),
        (Loading::Video, 0.2),
        (Loading::Notes, 0.4),
    ] {
        let next = scene.next_load(&chart);
        assert_eq!((next.step, next.progress), (step, progress));
        assert!(!scene.ready());
    }
    scene.abort_load();
    assert_eq!(scene.next_load(&chart).step, Loading::Done);
    assert!(!scene.ready());
    for (instruments, delay) in [(false, -1.0), (true, -5.0)] {
        scene.start();
        assert!(!scene.ready());
        for step in [Loading::Camera, Loading::Video, Loading::Notes] {
            assert_eq!(scene.next_load(&chart).step, step);
        }
        // Instruments can be discovered only after the chart has been parsed.
        if instruments {
            chart.dance = cached_dance();
        }
        let music = scene.next_load(&chart);
        assert_eq!(music.step, Loading::Music);
        assert_eq!(music.delay, delay);
        assert_eq!(music.translate_stems, instruments);
        let menu = scene.next_load(&chart);
        assert_eq!((menu.step, menu.progress), (Loading::Menu, 0.7));
        assert!(!scene.ready());
        let complete = scene.next_load(&chart);
        assert_eq!((complete.step, complete.progress), (Loading::Complete, 1.0));
        assert!(scene.ready());
        assert_eq!(scene.next_load(&chart).step, Loading::Done);
        scene.set_menu(false);
        assert_eq!(scene.controller_events(&chart, false), instruments);
        assert!(!scene.controller_events(&chart, true));
        scene.set_menu(true);
        assert!(!scene.controller_events(&chart, false));
        scene.reset();
        assert!(!scene.ready());
    }
}
