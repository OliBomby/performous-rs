use performous::input::{types::*, *};

const MODES: Modes = Modes {
    enabled: true,
    guitar: true,
    keytar: true,
    drumkit: true,
    dancepad: true,
};

const SOURCE: Source = Source {
    kind: SourceType::Joystick,
    device: 42,
    channel: 0,
};
const RAW: InputEvent = InputEvent {
    source: SOURCE,
    device: DevType::Generic,
    hw: 0,
    button: GENERIC_UNASSIGNED,
    nav: NavButton::None,
    value: 1.0,
    time: 1_000_000_000,
};
const EMPTY: Action = Action {
    source: SOURCE,
    device: DevType::Generic,
    button: NavButton::None,
    menu: NavMenu::None,
    time: 0,
    repeat: 0,
};

#[test]
fn either_side_of_the_platform_shortcut_controls_pause_and_volume() {
    let mut keys = keyboard();
    for (shortcut, left, right) in [(0xc0, 0x40, 0x80), (0xc00, 0x400, 0x800)] {
        for (code, expected) in [
            (19, GENERIC_PAUSE),
            (82, GENERIC_VOLUME_UP),
            (81, GENERIC_VOLUME_DOWN),
        ] {
            for modifiers in [left, right, shortcut] {
                assert_eq!(
                    keys.key(code, true, modifiers, shortcut, MODES).button,
                    expected
                );
                assert_eq!(keys.key(code, false, 0, shortcut, MODES).button, expected);
            }
            assert_eq!(
                keys.key(code, true, left | 0x100, shortcut, MODES).button,
                GENERIC_UNASSIGNED
            );
        }
    }
}

#[test]
fn keyboard_keeps_chords_stable_through_screen_and_modifier_changes() {
    let mut keys = keyboard();
    let disabled = Modes {
        enabled: false,
        guitar: false,
        keytar: false,
        drumkit: false,
        dancepad: false,
    };
    let shortcut = 0xc0;
    let fret = keys.key(29, true, 0, shortcut, MODES);
    assert_eq!((fret.device, fret.button), (DevType::Guitar, GUITAR_GREEN));
    assert!(!keys.idle());
    for (code, down, button) in [
        (40, true, GUITAR_PICK_DOWN),
        (29, false, GUITAR_GREEN),
        (40, false, GUITAR_PICK_DOWN),
    ] {
        let key = keys.key(code, down, shortcut, shortcut, disabled);
        assert!(key.message.is_empty());
        assert_eq!((key.device, key.button), (DevType::Guitar, button));
    }
    assert!(keys.idle());
    let up = keys.key(82, true, shortcut, shortcut, disabled);
    assert_eq!(up.message, " all instruments disabled.");
    assert_eq!(up.button, GENERIC_VOLUME_UP);
    assert_eq!(
        keys.key(82, false, 0, shortcut, MODES).button,
        GENERIC_VOLUME_UP
    );
    assert_eq!(
        keys.key(82, true, 0x100, shortcut, MODES).button,
        GENERIC_UNASSIGNED
    );
    assert_eq!(keys.key(82, true, 0, shortcut, MODES).button, DANCEPAD_UP);
}

#[test]
fn midi_and_joystick_preserve_ranges_and_release_semantics() {
    assert_eq!(joystick_axis(i16::MIN), -1.0);
    assert_eq!(joystick_axis(i16::MAX), 1.0);
    for v in -33..=32 {
        assert_eq!(joystick_axis(v), 0.0);
    }
    assert!(joystick_axis(-34) < 0.0 && joystick_axis(33) > 0.0);
    let note = midi_note(0x7f_24_99);
    assert_eq!(
        (note.channel, note.note, note.velocity, note.value),
        (10, 36, 127, 1.0)
    );
    assert_eq!(midi_note(0x10_24_9f).channel, 16);
    assert_eq!(midi_note(0x40_24_90).value, 64.0 / 127.0);
    assert_eq!(midi_note(0x40_24_80).velocity, 0);
    assert_eq!(midi_note(0x00_24_90).value, 0.0);
    assert_eq!(midi_note(0x40_24_a0).channel, 0);
}

#[test]
fn shipped_profiles_load_and_diagnose_malformed_bindings() {
    let shipped = parse_profiles(include_str!("../data/config/controllers.xml")).unwrap();
    assert_eq!(shipped.definitions.len(), 27);
    let mapping = r#"<controllers><joystick><controller type="guitar" name="test">
    <mapping><button map="green"/></mapping></controller></joystick></controllers>"#;
    let err = parse_profiles(mapping).err().unwrap();
    assert_eq!(
        err,
        "2 element button Mandatory attribute hw is missing or invalid"
    );
    let profiles =
        parse_profiles(&mapping.replace("map=\"green\"", "hw=\"4\" map=\"bad-key\"")).unwrap();
    assert_eq!(
        profiles.warnings,
        ["Unknown button name=BAD_KEY in controllers.xml."]
    );
    assert_eq!(
        profiles.definitions[0].mappings[0].buttons[0],
        GENERIC_UNASSIGNED
    );
}

#[test]
fn profiles_apply_inclusive_filters_override_mappings_and_prefer_device_buttons() {
    let defs = parse_profiles(
        r#"<controllers><joystick><controller type="dancepad" name="dance">
    <device min="1" max="42" regex="Pad" latency="0,052"/>
    <channel min="0" max="2"/>
    <mapping><button hw="1" map="up"/><button hw="1" map="down-left"/>
    <hat hw="0" up="up" down="down" left="left" right="right"/></mapping>
    </controller></joystick></controllers>"#,
    )
    .unwrap();
    let def = &defs.definitions[0];
    assert!(def.matches(SOURCE));
    assert!(def.matches(Source {
        device: 1,
        channel: 2,
        ..SOURCE
    }));
    assert!(!def.matches(Source {
        channel: 3,
        ..SOURCE
    }));
    assert!(!def.matches(Source {
        device: 43,
        ..SOURCE
    }));
    assert!(!def.matches(Source {
        kind: SourceType::Midi,
        ..SOURCE
    }));
    let mut router = router();
    let button = router.route(InputEvent { hw: 1, ..RAW }, def);
    assert_eq!(button.events[0].button, DANCEPAD_DOWN_LEFT);
    let hat = InputEvent {
        hw: HAT,
        value: 9.0,
        ..RAW
    };
    let diagonal = router.route(hat, def);
    assert_eq!(diagonal.count, 4);
    let values = diagonal.events[..4]
        .iter()
        .map(|e| (e.button, e.value))
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [
            (DANCEPAD_UP, 1.0),
            (DANCEPAD_DOWN, 0.0),
            (DANCEPAD_LEFT, 1.0),
            (DANCEPAD_RIGHT, 0.0)
        ]
    );
    assert_eq!(diagonal.events[0].time, 948_000_000);
    let dup = router.route(hat, def);
    assert!(dup.mapped && dup.count == 0);
    assert!(!router.route(RAW, def).mapped);
    assert_eq!(router.route(InputEvent { value: 8.0, ..hat }, def).count, 1);
}

#[test]
fn guitar_axis_routes_in_order_and_repeats_once_per_frame_after_a_stall() {
    let defs = parse_profiles(
        r#"<controllers><joystick><controller type="guitar" name="test">
    <mapping><axis hw="2" map="whammy" negative="pick-up" positive="pick-down"/></mapping>
    </controller></joystick></controllers>"#,
    )
    .unwrap();
    let def = &defs.definitions[0];
    let mut router = router();
    router.process(RAW.time);
    let axis = InputEvent {
        hw: AXIS + 2,
        value: -0.75,
        ..RAW
    };
    let batch = router.route(axis, def);
    assert_eq!(batch.count, 3);
    assert_eq!(batch.events[0].nav, NavButton::None);
    assert_eq!(batch.events[1].value, 0.0);
    assert_eq!(batch.events[2].value, 0.75);
    let mut nav = EMPTY;
    assert!(router.next_action(&mut nav));
    assert_eq!(
        (nav.menu, nav.button, nav.repeat),
        (NavMenu::APrev, NavButton::Up, 0)
    );
    for ms in [50, 100, 150, 201, 251, 301, 351, 400] {
        router.process(RAW.time + ms * 1_000_000);
        assert!(!router.next_action(&mut nav));
    }
    for (index, ms) in (401..=2501).step_by(50).enumerate() {
        router.process(RAW.time + ms * 1_000_000);
        if router.next_action(&mut nav) {
            if index == 0 {
                assert_eq!(nav.repeat, 1);
            }
            if nav.repeat == 2 {
                assert_eq!(nav.time, RAW.time + 582_818_181);
            }
        }
        assert!(!router.next_action(&mut nav));
    }
    assert!(nav.repeat >= 10);
    router.route(InputEvent { value: 0.0, ..axis }, def);
    for ms in (2510..3000).step_by(10) {
        router.process(RAW.time + ms * 1_000_000);
    }
    assert!(!router.next_action(&mut nav));
}

#[test]
fn instrument_claim_keeps_join_events_and_releases_abandoned_input() {
    let mut router = router();
    let mut event = RAW;
    assert!(router.direct(&mut InputEvent {
        device: DevType::Guitar,
        button: GUITAR_RED,
        ..RAW
    }));
    assert!(!router.can_claim(SOURCE.key()));
    router.enable_devices(true);
    let mut first = InputEvent {
        device: DevType::Guitar,
        button: GUITAR_GREEN,
        ..RAW
    };
    let mut second = InputEvent {
        time: RAW.time + 999,
        value: 0.0,
        ..first
    };
    assert!(router.direct(&mut first));
    assert!(router.direct(&mut second));
    let mut player = router.claim(SOURCE).unwrap();
    assert_eq!(player.device, DevType::Guitar);
    assert_eq!(player.source, SOURCE);
    assert!(!router.can_claim(SOURCE.key()));
    assert!(router.claim(SOURCE).is_err());
    assert!(player.events.pop(&mut event));
    assert_eq!(event.button, first.button);
    assert!(player.events.pop(&mut event));
    assert_eq!(event.time, second.time);
    assert!(!player.events.pop(&mut event));
    assert!(router.direct(&mut first));
    drop(player);
    assert!(!router.can_claim(SOURCE.key()));
    assert!(router.direct(&mut second));
    let mut rejoined = router.claim(SOURCE).unwrap();
    assert!(rejoined.events.pop(&mut event));
    assert_eq!(event.value, 0.0);
    assert!(!rejoined.events.pop(&mut event));
}

#[test]
fn disabling_devices_preserves_claims_and_queued_events_on_distinct_channels() {
    let mut router = router();
    router.enable_devices(true);
    let other = Source {
        channel: 1,
        ..SOURCE
    };
    let mut press = InputEvent {
        device: DevType::Guitar,
        button: GUITAR_WHAMMY,
        ..RAW
    };
    assert!(router.direct(&mut press));
    assert!(router.direct(&mut InputEvent {
        source: other,
        ..press
    }));
    let mut player = router.claim(SOURCE).unwrap();
    router.enable_devices(false);
    assert!(router.direct(&mut InputEvent {
        value: 0.0,
        ..press
    }));
    let mut event = RAW;
    assert!(player.events.pop(&mut event));
    assert!(!player.events.pop(&mut event));
    assert!(router.can_claim(other.key()));
    router.enable_devices(true);
    assert!(router.direct(&mut InputEvent { time: 500, ..press }));
    assert!(player.events.pop(&mut event));
    assert_eq!(event.time, 500);
    assert_eq!(router.claim(other).unwrap().source, other);
}

#[test]
fn shipped_joysticks_match_raw_names_in_profile_name_order() {
    let mut bindings = bindings();
    for profile in parse_profiles(include_str!("../data/config/controllers.xml"))
        .unwrap()
        .definitions
    {
        let definition = bindings.define(profile).unwrap();
        assert!(!definition.replaced);
        assert!(!definition.native);
    }
    for (device, (name, expected)) in [
        (&b"USB Joystick USB Gamepad"[..], "DANCEPAD_2TECH"),
        (
            b"\xffHarmonix Guitar Wireless Xbox",
            "GUITAR_ROCKBAND_XBOX360",
        ),
        (b"Harmonix Guitar X\r Xbox", ""),
        (b"Harmonix Drum Kit for Xbox", "DRUMS_ROCKBAND_XBOX360"),
        (b"Harmonix Drum kit for Xbox", "DRUMS_ROCKBAND_XBOX360"),
        (b"WiseGroup.,Ltd USB Deluxe Dance Mat", "DANCEPAD_GENERIC"),
        (b"WiseGroupX,Ltd USB Deluxe Dance Mat", ""),
        (
            b"Licensed by Sony Computer Entertainment Guitar Hero4 for PlayStation (R) 3",
            "GUITAR_GUITARHERO4_PS3",
        ),
        (b"GuitarHero for Playstation", "GUITAR_GUITARHERO5"),
    ]
    .into_iter()
    .enumerate()
    {
        let source = Source {
            device: device as u32,
            ..SOURCE
        };
        let assignment = bindings.assign(source, name).unwrap();
        assert_eq!(assignment.found, !expected.is_empty());
        assert_eq!(assignment.name, expected);
    }
}

#[test]
fn profile_overrides_retain_filter_priority_and_cache_even_misses() {
    let mut bindings = bindings();
    let mut profiles = parse_profiles(
        r#"<controllers><joystick>
            <controller type="guitar" name="Z"><device regex="Pad"/></controller>
            <controller type="drumkit" name="A"><device regex="Pad"/></controller>
            <controller type="dancepad" name="A"><device regex="^Pad(?=1)" min="42"/>
                <mapping><button hw="0" map="up"/></mapping></controller>
        </joystick></controllers>"#,
    )
    .unwrap()
    .definitions
    .into_iter();
    bindings.define(profiles.next().unwrap()).unwrap();
    let first = bindings.define(profiles.next().unwrap()).unwrap();
    let replacement = bindings.define(profiles.next().unwrap()).unwrap();
    assert_eq!(first.index, replacement.index);
    assert!(replacement.native && replacement.replaced);
    let mut router = router();
    assert_eq!(
        router.route_device(RAW, &bindings).state,
        SourceState::Unknown
    );
    assert_eq!(bindings.assign(SOURCE, b"Pad1").unwrap().name, "A");
    assert_eq!(bindings.assign(SOURCE, b"Other").unwrap().name, "A");
    let batch = router.route_device(RAW, &bindings);
    assert_eq!(batch.state, SourceState::Assigned);
    assert_eq!(batch.count, 1);
    assert_eq!(batch.events[0].device, DevType::DancePad);
    assert_eq!(batch.events[0].button, DANCEPAD_UP);
    let outside = Source {
        device: 41,
        ..SOURCE
    };
    assert_eq!(bindings.assign(outside, b"Pad1").unwrap().name, "Z");
    let unknown = Source {
        channel: 1,
        ..SOURCE
    };
    assert!(!bindings.assign(unknown, b"Other").unwrap().found);
    assert!(!bindings.assign(unknown, b"Pad1").unwrap().found);
    assert_eq!(
        router
            .route_device(
                InputEvent {
                    source: unknown,
                    ..RAW
                },
                &bindings
            )
            .state,
        SourceState::Missing
    );
}

#[test]
fn keyboard_aliases_release_only_after_the_last_physical_key() {
    for (first, second, button) in [(81, 90, DANCEPAD_DOWN), (29, 58, GUITAR_GREEN)] {
        let mut router = router();
        router.enable_devices(true);
        for (scancode, down, changed) in [
            (first, true, true),
            (second, true, false),
            (second, true, false),
            (second, false, false),
            (first, false, true),
        ] {
            let key = router.key_event(
                KeyPress {
                    scancode,
                    logical: None,
                    down,
                    modifiers: 0,
                    shortcut: 192,
                    time: 0,
                },
                MODES,
            );
            assert_eq!(key.event.button, button);
            assert_eq!(key.changed, changed, "key {scancode} down={down}");
            assert_eq!(router.needs_modes(), !down && scancode == first);
        }
    }
}

#[test]
fn keyboard_delivery_consumes_repeats_and_preserves_a_chord_until_release() {
    let mut router = router();
    let press = KeyPress {
        scancode: 29,
        logical: None,
        down: true,
        modifiers: 0,
        shortcut: 192,
        time: RAW.time,
    };
    assert!(!router.needs_modes());
    let unavailable = router.key_event(press, MODES);
    assert!(!unavailable.changed);
    assert_eq!(unavailable.event.button, GENERIC_UNASSIGNED);
    router.enable_devices(true);
    assert!(router.needs_modes());
    let fret = router.key_event(press, MODES);
    assert!(fret.changed);
    assert_eq!(fret.event.source.kind, SourceType::Keyboard);
    assert_eq!(fret.event.source.channel, DevType::Guitar as u32);
    assert!(!router.needs_modes());
    let repeated = router.key_event(press, Modes::default());
    assert!(!repeated.changed);
    assert_eq!(repeated.event.button, GUITAR_GREEN);
    let mut player = router.claim(fret.event.source).unwrap();
    let mut event = RAW;
    assert!(player.events.pop(&mut event));
    assert_eq!(event.time, press.time);
    assert_eq!(event.hw, press.scancode);
    assert!(!player.events.pop(&mut event));
    router.enable_devices(false);
    let release = router.key_event(
        KeyPress {
            down: false,
            modifiers: 192,
            ..press
        },
        Modes::default(),
    );
    assert!(release.changed);
    assert_eq!(release.event.button, GUITAR_GREEN);
    assert_eq!(release.event.value, 0.0);
    assert!(!player.events.pop(&mut event));
    let nav = router.key_event(
        KeyPress {
            scancode: 82,
            ..press
        },
        MODES,
    );
    assert_eq!(nav.event.button, GENERIC_UP);
    assert_eq!(nav.message, " all instruments disabled.");
}

#[test]
fn raw_devices_keep_instance_channel_time_and_log_labels() {
    let motion = joystick_motion(-1, 255, i16::MIN, 407);
    assert_eq!(motion.source.device, u32::MAX);
    assert_eq!(motion.time, 407);
    assert_eq!(
        motion.describe().unwrap(),
        "(Joystick 4294967295) axis hw=255 value=-1"
    );
    assert_eq!(
        joystick_hat(5, 0, 9, 0).describe().unwrap(),
        "(Joystick 5) hat hw=0 upleft"
    );
    assert_eq!(
        joystick_hat(5, 2, 0, 0).describe().unwrap(),
        "(Joystick 5) hat hw=2 centered"
    );
    let mut button = joystick_button(42, 3, false, 45);
    assert_eq!(button.value, 0.);
    assert_eq!(button.source, SOURCE);
    assert_eq!(button.button, GENERIC_UNASSIGNED);
    button.button = GUITAR_PICK_UP;
    button.device = DevType::Guitar;
    assert_eq!(
        button.describe().unwrap(),
        "(Joystick 42) GUITAR PICK_UP (NavButton::UP) value=0"
    );
    let note = midi_note(0x7f2a91).event(8, 491);
    assert_eq!(button.source.key(), (1 << 20) | (42 << 10));
    assert_eq!(note.source.key(), (2 << 20) | (8 << 10) | 2);
    assert_eq!(note.time, 491);
    assert_eq!(
        note.describe().unwrap(),
        "(MIDI device 8, channel 2) button hw=42 1"
    );
}

#[test]
fn desktop_filters_replace_previous_expressions_and_keep_absent_distinct_from_empty() {
    let mut bindings = bindings();
    let install = |bindings: &mut Bindings, filter: &str| {
        let xml = format!(
            r#"<controllers><joystick><controller type="dancepad" name="test"><device {filter}/></controller></joystick></controllers>"#
        );
        bindings.install(parse_profiles(&xml).unwrap()).unwrap();
    };
    install(&mut bindings, "");
    assert!(!bindings.assign(SOURCE, b"Pad").unwrap().found);
    install(&mut bindings, r#"regex="""#);
    assert!(bindings.assign(SOURCE, b"").unwrap().found);
    install(&mut bindings, r#"regex="^Pad(?=1)|Z-([0-9])\1""#);
    assert!(bindings.assign(SOURCE, b"Pad1").unwrap().found);
    assert!(
        bindings
            .assign(
                Source {
                    device: 43,
                    ..SOURCE
                },
                b"\xffZ-99"
            )
            .unwrap()
            .found
    );
    assert!(
        !bindings
            .assign(
                Source {
                    device: 44,
                    ..SOURCE
                },
                b"Z-10"
            )
            .unwrap()
            .found
    );
    install(&mut bindings, r#"regex="Guitar""#);
    assert!(!bindings.assign(SOURCE, b"Pad1").unwrap().found);
}
