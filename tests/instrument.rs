use performous::{
    input::types::DevType,
    instrument::{displayed_score, menu, participate, popup},
};

#[test]
fn participation_waits_for_join_then_expires_on_the_twentieth_inactive_note() {
    let mut player = participate(10.);
    assert!(player.joining(12.999));
    assert!(!player.joining(13.));
    assert!(!player.show_pause_menu(true));
    assert!(player.show_pause_menu(false));
    assert!(!player.show_pause_menu(false));
    for _ in 0..50 {
        player.note_passed(12.99);
    }
    assert_eq!(player.passed, 0);
    for _ in 0..19 {
        player.note_passed(13.);
    }
    assert!(!player.dead());
    player.note_passed(14.);
    assert!(player.dead());
    assert_eq!(player.count(14., 16.), "");
    player.active();
    assert!(!player.dead());
    let mut unjoined = participate(f64::NAN);
    unjoined.active();
    assert!(unjoined.dead());
}

#[test]
fn countdown_and_popup_boundaries_preserve_the_original_frame_order() {
    let mut player = participate(-2.);
    assert_eq!(player.join_time, -1.);
    for (time, text) in [
        (0.99, ""),
        (1.0, "- 3 -"),
        (1.9, ""),
        (2.0, "- 2 -"),
        (3.0, "- 1 -"),
        (4.0, "Rock On!"),
        (4.1, ""),
        (5.0, ""),
    ] {
        assert_eq!(player.count(time, 5.), text);
    }
    let mut mid = participate(6.);
    assert_eq!(mid.count(6., 1.), "- 3 -");
    assert_eq!(mid.count(10., 1.), "");
    assert!(!popup(0.999).reverse);
    assert!(popup(1.).reverse);
    assert_eq!(popup(0.5).alpha, 0.5);
    assert_eq!(popup(0.5).depth, 0.25);
    assert_eq!(displayed_score(0.5, 50.), 25);
    assert_eq!(displayed_score(1e8, 1.), 10000);
    assert_eq!(displayed_score(f64::NAN, 1.), 0);
}

#[test]
fn menu_key_hints_and_arrow_placement_follow_the_instrument() {
    let panel = |device, keyboard, lefty| menu(device, keyboard, lefty, 1.0, 0.6, 0.1, 5);
    let right = panel(DevType::GUITAR, true, false);
    let left = panel(DevType::GUITAR, true, true);
    let drums = panel(DevType::DRUMS, true, false);
    let pad = panel(DevType::DANCEPAD, true, false);
    assert_eq!((right.left_key, right.right_key), (b'1', b'2'));
    assert_eq!((left.left_key, left.right_key), (b'Z', b'X'));
    assert_eq!((drums.left_key, drums.right_key), (b'U', b'P'));
    assert!(drums.drum_keys && drums.up_down && !right.up_down);
    assert_eq!((drums.left, drums.right), (right.right, right.left));
    assert!(pad.up_down && !pad.drum_keys);
    assert_eq!((pad.left_key, pad.right_key), (0, 0));
    assert_eq!(panel(DevType::DRUMS, false, true).left_key, 0);
    assert_eq!(right.scale, 0.5);
}

use performous::{
    input::{
        GENERIC_CANCEL, GENERIC_START, GUITAR_GODMODE, GUITAR_GREEN, GUITAR_PICK_UP, GUITAR_RED,
        GUITAR_WHAMMY,
        types::{NavButton, SourceType},
    },
    instrument::types::{Action, Control, Dispatch},
};

fn press(device: DevType, button: u32) -> Control {
    Control {
        device,
        keyboard: false,
        lefty: false,
        menu: false,
        source: SourceType::JOYSTICK,
        nav: NavButton::NONE,
        button,
        value: 1.0,
    }
}

#[test]
fn dance_releases_finish_holds_in_the_menu_and_menu_presses_never_hit_mines() {
    let mut player = participate(-5.);
    let mut event = press(DevType::DANCEPAD, 3);
    event.menu = true;
    event.nav = NavButton::START;
    let close = player.route(event, 0.);
    assert_eq!(
        (close.action, close.dispatch),
        (Action::Close, Dispatch::Adjust)
    );
    event.value = -0.0;
    let release = player.route(event, 0.);
    assert_eq!(
        (release.action, release.dispatch),
        (Action::Idle, Dispatch::Play)
    );
    event.value = 0.1;
    event.menu = false;
    let open = player.route(event, 0.);
    assert_eq!((open.action, open.dispatch), (Action::Open, Dispatch::Play));
    for button in [10, GENERIC_CANCEL, u32::MAX] {
        assert_eq!(
            player.route(Control { button, ..event }, 0.).dispatch,
            Dispatch::Skip
        );
    }
}

#[test]
fn drum_layers_mirror_only_specific_pads_and_keep_the_original_navigation() {
    let mut player = participate(-5.);
    for layer in 0..=8 {
        for pad in 0..=10 {
            let code = layer << 8 | pad;
            let mut event = press(DevType::DRUMS, code);
            event.lefty = true;
            event.menu = true;
            event.nav = NavButton::LEFT;
            let route = player.route(event, 0.);
            let expected = match layer {
                0 | 1 if (1..=4).contains(&pad) => 5 - pad,
                2 if pad == 2 || pad == 3 => 5 - pad,
                _ => pad,
            };
            assert_eq!(route.button, layer << 8 | expected);
            assert_eq!(route.panel, expected);
            assert_eq!(route.flash, layer < 8 && pad < 10);
            assert!(!route.hold);
            assert_eq!(route.action, Action::Decrease);
            assert_eq!(route.fret_action, 0);
            event.source = SourceType::MIDI;
            assert_eq!(player.route(event, 0.).button, code);
        }
    }
}

#[test]
fn guitar_animations_and_menu_actions_precede_gameplay() {
    let mut player = participate(0.);
    player.passed = 20;
    let mut event = press(DevType::GUITAR, GUITAR_PICK_UP);
    let pick = player.route(event, -2.01);
    assert!(!player.dead());
    assert_eq!(pick.dispatch, Dispatch::Reopen);
    assert!(pick.flash && !pick.hold && pick.panel == 0);
    assert_eq!(player.route(event, -2.).dispatch, Dispatch::Play);
    for button in [GUITAR_WHAMMY, GUITAR_GODMODE] {
        let special = player.route(Control { button, ..event }, -3.);
        assert_eq!(special.dispatch, Dispatch::Play);
        assert!(!special.flash && !special.hold);
    }
    event.menu = true;
    event.nav = NavButton::DOWN;
    event.button = GUITAR_GREEN;
    let green = player.route(event, 0.);
    assert_eq!((green.action, green.fret_action), (Action::Next, -1));
    assert!(green.flash && green.hold && green.panel == 1);
    event.button = GUITAR_RED;
    assert_eq!(player.route(event, 0.).fret_action, 1);
    event.value = 0.;
    let release = player.route(event, 0.);
    assert_eq!(release.dispatch, Dispatch::Adjust);
    assert!(release.hold && !release.flash);
    assert_eq!((release.action, release.fret_action), (Action::Idle, 0));
    event.menu = false;
    event.button = GENERIC_START;
    event.nav = NavButton::START;
    for device in [DevType::GUITAR, DevType::DRUMS] {
        let start = Control {
            device,
            value: 1.,
            ..event
        };
        let open = player.route(start, 0.);
        assert_eq!((open.action, open.dispatch), (Action::Open, Dispatch::Skip));
        // Closing the menu on press must survive the subsequent release.
        let release = player.route(Control { value: 0., ..start }, 0.);
        assert_eq!(
            (release.action, release.dispatch),
            (Action::Idle, Dispatch::Skip)
        );
    }
    event.button = GENERIC_CANCEL;
    assert_eq!(player.route(event, 0.).button, GUITAR_GODMODE);
    event.keyboard = true;
    assert_eq!(player.route(event, 0.).button, GENERIC_CANCEL);
}

use performous::instrument::{
    level_name, miss_sample, tracks,
    types::{Choice, Search},
};

fn song_band(names: &[&str], pitches: &[u32]) -> performous::guitar::types::Band {
    let mut band = performous::guitar::types::Band::default();
    for name in names {
        band.add_header(name);
    }
    for part in &mut band.parts {
        for &pitch in pitches {
            part.lane_mut(pitch);
        }
    }
    band
}

#[test]
fn band_track_filter_and_default_difficulty_respect_song_order() {
    let mut guitar = tracks(DevType::GUITAR);
    let mut drums = tracks(DevType::DRUMS);
    for list in [&mut guitar, &mut drums] {
        assert!(!list.start(0));
        list.cycle(-1);
        assert!(list.current().is_empty());
        let instruments = song_band(
            &[
                "Rhythm guitar",
                "Keyboard",
                "Guitar",
                "Drums toms",
                "Drums snare",
                "Drums cymbals",
                "Drums",
                "Bass",
            ],
            &[59, 64, 65, 71, 72, 88, 100, 101],
        );
        list.add_band(&instruments);
    }
    assert!(guitar.start(7));
    assert_eq!(guitar.current(), "Guitar");
    assert_eq!(guitar.alternate_neck(), "bassneck.svg");
    assert_eq!(guitar.candidates(Search::Initial, 0, 0), [2, 1, 3, 4, 0]);
    assert_eq!(guitar.candidates(Search::Keep, 4, 0), [4, 0, 1, 2, 3]);
    assert_eq!(guitar.mode_name(2, true), "Guitar - Medium");
    guitar.cycle(-1);
    assert_eq!(guitar.current(), "Rhythm guitar");
    guitar.cycle(-1);
    assert_eq!(guitar.neck(), "bassneck.svg");
    assert_eq!(guitar.alternate_neck(), "guitarneck.svg");
    guitar.cycle(1);
    assert_eq!(guitar.index(), 0);
    assert!(!guitar.choose("Keyboard"));
    assert!(drums.start(3));
    assert_eq!(drums.entries().len(), 4);
    assert_eq!(drums.neck(), "drumneck.svg");
    assert!(drums.choose("Drums toms"));
    assert_eq!(drums.neck(), "guitarneck.svg");
    assert_eq!(drums.change(3, 0, 0, true).choice, Choice::Rejoin);
    assert_eq!(miss_sample(true, 7), "drum hi-hat");
    assert_eq!(miss_sample(false, 11), "guitar fail6");
}

#[test]
fn backwards_band_search_wraps_at_zero_and_skips_missing_levels() {
    let mut guitar = tracks(DevType::GUITAR);
    guitar.add_band(&song_band(&["Bass"], &[60, 65, 77, 85, 96]));
    assert!(guitar.start(0));
    assert_eq!(guitar.levels(), [0, 1, 3, 4]);
    assert_eq!(guitar.candidates(Search::Step, 0, -1), [4, 3, 1]);
    assert_eq!(guitar.candidates(Search::Step, 3, 1), [4, 0, 1]);
    assert!(guitar.candidates(Search::Step, 3, 0).is_empty());
    assert_eq!(guitar.candidates(Search::Step, 1, 2), [3, 0, 4]);
    assert_eq!(level_name(DevType::GUITAR, -1), "");
    assert_eq!(level_name(DevType::DRUMS, 0), "Kids");
}

#[test]
fn dance_levels_do_not_wrap_and_track_changes_precede_level_changes() {
    let mut dance = tracks(DevType::DANCEPAD);
    use performous::charts::{dance_tracks, types::Steps};
    let charts = dance_tracks(
        [
            (true, 4),
            (true, 2),
            (false, 3),
            (true, 1),
            (true, 2),
            (true, 9),
        ]
        .into_iter()
        .map(|(single, difficulty)| Steps {
            mode: if single {
                "dance-single"
            } else {
                "dance-double"
            }
            .into(),
            difficulty,
            ..Default::default()
        })
        .collect(),
        vec![],
    );
    dance.add_dance(&charts);
    assert!(dance.start(0));
    assert_eq!(dance.current(), "dance-single");
    assert_eq!(dance.mode_name(4, true), "dance-single - Challenge (kbd)");
    assert_eq!(dance.mode_name(0, false), "dance-single - Beginner");
    assert_eq!(dance.candidates(Search::Step, 0, 0), [1, 2, 4]);
    assert_eq!(dance.candidates(Search::Step, 2, -1), [1]);
    assert!(dance.candidates(Search::Step, 4, 1).is_empty());
    assert_eq!(dance.change(0, 0, 4, true).choice, Choice::Track);
    let change = dance.change(1, 1, 4, true);
    assert_eq!((change.choice, change.level), (Choice::Level, 2));
    assert_eq!(dance.change(1, 2, 4, false).choice, Choice::Keep);
    assert_eq!(dance.change(1, 2, 4, true).choice, Choice::Rejoin);
    dance.cycle(1);
    assert_eq!(dance.current(), "dance-double");
    dance.cycle(0);
    assert_eq!(dance.current(), "dance-single");
}

#[test]
fn join_panel_applies_frets_after_navigation_and_keeps_lefty_between_menus() {
    use performous::instrument::{
        panel,
        types::{Item, JoinLabels, PanelEffect, PauseLabels},
    };
    let mut list = tracks(DevType::GUITAR);
    let mut options = panel();
    assert!(!options.join(&list, 1, JoinLabels::default()));
    list.add_band(&song_band(&["Guitar", "Bass"], &[60, 65, 77, 85, 96]));
    assert!(list.start(0));
    assert!(options.join(&list, 1, JoinLabels::default()));
    assert_eq!(options.rows.len(), 5);
    options.refresh("Lead".into(), "Easy".into(), "OFF".into());
    let mut player = participate(0.);
    let mut hit = |button, nav| {
        player.route(
            Control {
                menu: true,
                nav,
                ..press(DevType::GUITAR, button)
            },
            0.,
        )
    };
    let effects = options.apply(&hit(GUITAR_GREEN, NavButton::DOWN), &list);
    assert_eq!(effects[1].effect, PanelEffect::Changed);
    assert_eq!(effects[1].name, "Lead");
    assert_eq!(list.adjust(&options, 1).choice, Choice::Track);
    assert_eq!(list.current(), "Bass");
    assert!(options.join(&list, 1, JoinLabels::default()));
    options.nav.select(1, options.rows.len());
    options.apply(&hit(GUITAR_RED, NavButton::DOWN), &list);
    assert_eq!(list.adjust(&options, 1).level, 3);
    options.apply(&hit(GUITAR_RED, NavButton::DOWN), &list);
    assert!(options.lefty);
    options.apply(&hit(GUITAR_PICK_UP, NavButton::CANCEL), &list);
    options.pause(true, PauseLabels::default());
    assert!(options.lefty && !options.nav.open);
    assert_eq!(options.rows[1].item, Item::Report);
    let report = options.apply(&hit(GUITAR_RED, NavButton::DOWN), &list);
    assert_eq!(report[1].effect, PanelEffect::Report);
    options.apply(&hit(GUITAR_RED, NavButton::DOWN), &list);
    assert_eq!(list.adjust(&options, 3).choice, Choice::Rejoin);
    let restart = options.apply(&hit(GUITAR_RED, NavButton::DOWN), &list);
    assert_eq!(restart[1].effect, PanelEffect::Restart);
    assert!(options.rows.is_empty());
    options.pause(false, PauseLabels::default());
    assert_eq!(options.rows[1].item, Item::Rejoin);
}

#[test]
fn join_panel_hides_unavailable_options_and_dims_fixed_choices() {
    use performous::instrument::{
        panel,
        types::{Item, JoinLabels},
    };
    let mut options = panel();
    for device in [DevType::DRUMS, DevType::GUITAR] {
        let mut list = tracks(device);
        list.add_band(&song_band(&["Guitar", "Drums"], &[85]));
        assert!(list.start(0));
        assert!(options.join(&list, 0, JoinLabels::default()));
        let mut rows = options.rows.iter();
        assert_eq!(rows.next().unwrap().item, Item::Close);
        if device == DevType::GUITAR {
            let track = rows.next().unwrap();
            assert!(!track.enabled);
            assert_eq!(track.item, Item::Track);
        }
        let difficulty = rows.next().unwrap();
        assert!(!difficulty.enabled);
        assert_eq!(difficulty.item, Item::Difficulty);
        assert_eq!(rows.next().unwrap().item, Item::Lefty);
        assert_eq!(rows.next().unwrap().item, Item::Quit);
        assert!(rows.next().is_none());
    }
}

#[test]
fn band_session_keeps_press_order_whammy_and_track_changes_in_the_report() {
    use performous::{
        guitar::types::{Part, Settings, Span},
        instrument::{
            band_session,
            types::{Action, Dispatch, Route},
        },
    };
    let mut band = band_session(Default::default());
    let mut player = participate(-1.);
    let mut track = Part {
        name: "Guitar".into(),
        ..Default::default()
    };
    track.lane_mut(96).notes = vec![Span { begin: 1., end: 1. }, Span { begin: 2., end: 2. }];
    assert!(band.select_part(&track, 4));
    assert!(!band.select_part(&track, 3));
    assert_eq!(band.report().charts().len(), 1);
    assert_eq!(band.report().charts()[0].track, "Guitar");
    assert_eq!(band.report().charts()[0].level, 4);
    assert_eq!(band.start_frame(1., Settings::default()), 1.);
    band.buttons(
        &Route {
            button: 0,
            panel: 1,
            hold: true,
            flash: true,
            action: Action::Idle,
            fret_action: 0,
            dispatch: Dispatch::Play,
        },
        1.,
    );
    assert!(band.game().pressed(1));
    band.play(0, 1., &mut player);
    band.play(11, 1., &mut player);
    band.play(11, 0., &mut player);
    band.play(0xf01, 0.5, &mut player);
    band.end_frame(&mut player);
    assert_eq!(band.game().state().streak, 1);
    assert_eq!(band.game().state().whammy, 0.5);
    assert_eq!(band.displayed_score(), 5000);
    band.start_frame(1.2, Settings::default());
    band.end_frame(&mut player);
    assert_eq!(player.passed, 1);
    band.rejoin();
    assert_eq!(band.displayed_score(), 0);
    assert_eq!(band.game().state().longest, 0);
}

#[test]
fn pro_drums_use_cymbals_outside_tom_markers() {
    use performous::guitar::{
        Guitar, Mode,
        types::{Part, Span},
    };
    let mut drums = Guitar::new(Mode {
        drums: true,
        pro: true,
        ..Default::default()
    });
    let mut part = Part::default();
    part.lane_mut(98).notes = [1., 2., 3.].map(|begin| Span { begin, end: begin }).into();
    part.lane_mut(110).notes.push(Span { begin: 2., end: 3. });
    assert!(drums.select(&part.frets, 4));
    let hits: Vec<_> = drums.chords().iter().map(|chord| chord.cymbal[2]).collect();
    assert_eq!(hits, [true, false, true]);
}

#[test]
fn drum_releases_do_not_repeat_the_last_strike() {
    use performous::{
        guitar::types::{Part, Settings, Span},
        instrument::band_session,
    };
    let mut drum = band_session(performous::guitar::Mode {
        drums: true,
        ..Default::default()
    });
    let mut player = participate(-1.);
    let mut track = Part {
        name: "Drums".into(),
        ..Default::default()
    };
    track.lane_mut(97).notes = vec![Span { begin: 1., end: 1. }, Span { begin: 2., end: 2. }];
    assert!(drum.select_part(&track, 4));
    drum.start_frame(1., Settings::default());
    assert!(!drum.play(1, 1., &mut player));
    assert!(!drum.play(1, 0., &mut player));
    drum.end_frame(&mut player);
    assert_eq!(drum.displayed_score(), 5000);
    assert_eq!(drum.game().state().streak, 1);
}

#[test]
fn instrument_menu_positions_only_visible_arrows_and_keyboard_hints() {
    use performous::instrument::{
        panel,
        types::{MarkKind as K, PauseLabels},
    };
    let mut panel = panel();
    panel.pause(true, PauseLabels::default());
    panel.nav.selected = 2;
    panel.rows[1].enabled = false;
    let first = panel.arrange(DevType::DRUMS, true, 0.6, 0.1);
    assert_eq!(first.scale, 0.);
    assert_eq!(panel.rows[1].alpha, 0.5);
    assert!(panel.rows[2].selected);
    assert_eq!(panel.marks.len(), 8);
    assert_eq!(
        panel.marks.iter().map(|m| m.kind).collect::<Vec<_>>(),
        [
            K::Left,
            K::Right,
            K::Up,
            K::Down,
            K::LeftKey,
            K::RightKey,
            K::LeftKey,
            K::LeftKey
        ]
    );
    assert_eq!(
        panel.marks[4..].iter().map(|m| m.key).collect::<Vec<_>>(),
        b"UPIO"
    );
    let y = panel.rows[2].y;
    assert_eq!(panel.marks[2].y, y - first.step);
    assert_eq!(panel.marks[7].y, y + first.step);
    let mut expected = first.y;
    for row in &panel.rows {
        assert_eq!(row.y.to_bits(), expected.to_bits());
        expected += first.step;
    }
    panel.measure(&first, 0.31);
    assert_eq!(panel.width, 0.31 + 2. * first.step + 0.2);
    panel.nav.selected = 0;
    let next = panel.arrange(DevType::DRUMS, true, 0.6, 0.1);
    assert!(next.scale > 0.);
    assert_eq!(panel.marks.len(), 6);
    assert_eq!(panel.marks[2].kind, K::Down);
    panel.nav.selected = 4;
    panel.arrange(DevType::DANCEPAD, true, 0.6, 0.1);
    assert_eq!(panel.marks.len(), 3);
    assert_eq!(panel.marks[2].kind, K::Up);
    panel.lefty = true;
    panel.arrange(DevType::GUITAR, true, 0.6, 0.1);
    assert_eq!(panel.marks.len(), 4);
    assert_eq!(panel.marks[2].key, b'Z');
    assert_eq!(panel.marks[3].key, b'X');
}
