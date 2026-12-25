use performous::settings::{types::*, *};

fn fields(values: &[&str]) -> Vec<Field> {
    values
        .iter()
        .map(|value| Field {
            bytes: value.as_bytes().to_vec(),
        })
        .collect()
}

fn entries(item: &mut Item) -> &mut Vec<Field> {
    match &mut item.current {
        Setting::Options(entries) | Setting::TextList(entries) => entries,
        _ => panic!("expected a list"),
    }
}

fn append(item: &mut Item, value: &[u8]) {
    entries(item).push(Field { bytes: value.to_vec() });
}

#[test]
fn empty_numeric_schema_values_keep_their_types_and_accept_overrides() {
    let mut config = settings();
    config
        .apply(
            r#"<performous><entry name="level" type="uint" value=""><limits/></entry></performous>"#,
            Layer::Schema,
        )
        .unwrap();
    config
        .apply(
            r#"<performous><entry name="level" type="int" value="7"/></performous>"#,
            Layer::User,
        )
        .unwrap();
    let item = config.items.remove("level").unwrap();
    assert_eq!(item.factory, Setting::Count(0));
    assert_eq!(item.current, Setting::Count(7));
}

#[test]
fn shipped_schema_imports_limits_units_and_menu_order() {
    let mut loader = settings();
    let warnings = loader
        .apply(include_str!("../data/config/schema.xml"), Layer::Schema)
        .unwrap();
    assert!(warnings.is_empty());
    let mut data = loader;
    assert_eq!(data.items.len(), 76);
    assert_eq!(data.menus[0].name, "game");
    let field = |name: &str| &data.items[name];
    let horizon = field("game/confirmation_horizon");
    assert_eq!(horizon.factory.number(), 8.);
    assert_eq!((horizon.bounds.minimum, horizon.bounds.maximum), (0., 61.));
    let video_bars = field("graphic/video_bars");
    assert_eq!(video_bars.factory.number(), 3.);
    assert_eq!(video_bars.labels[3], "Blurred video");
    assert_eq!(field("game/lyric_wrap").factory.number(), 1.);
    assert_eq!(field("game/lyric_shadow").factory.number(), 1.);
    assert_eq!(field("game/webserver_url").factory.fields(), fields(&[""]));
    assert_eq!(field("audio/normalize_songs").factory.number(), 1.);
    let model = field("audio/off_vocal_model");
    assert_eq!(model.factory.number(), 0.);
    assert_eq!(model.labels, ["MDX-Net HQ 3", "BS-RoFormer"]);
    assert!(
        data.menus
            .iter()
            .any(|menu| menu.name == "audio" && menu.items.contains(&model.name))
    );
    assert_eq!(field("audio/video_delay").factory.number(), f64::from(0.06f32));
    assert_eq!(field("game/datetime_format").current.fields().len(), 4);
    assert_eq!(language_id("Dutch"), 12);
    assert_eq!(language_id("Auto"), 1337);
    let mut control = data.items.remove("game/confirmation_horizon").unwrap();
    control.change(53);
    assert_eq!(control.display().unwrap().bytes, "∞".as_bytes());
    control.restore(true);
}

#[test]
fn enabling_normalization_does_not_opt_existing_users_into_tag_writes() {
    const KEY: &str = "audio/write_replaygain_tags";
    let mut loader = settings();
    loader
        .apply(include_str!("../data/config/schema.xml"), Layer::Schema)
        .unwrap();
    loader
        .apply(
            r#"<performous><entry name="audio/normalize_songs" type="bool" value="true"/></performous>"#,
            Layer::User,
        )
        .unwrap();
    let mut data = loader;
    let audio = data.menus.iter().find(|menu| menu.name == "audio").unwrap();
    assert!(audio.items.iter().any(|key| key == KEY));
    let mut option = data.items.remove(KEY).unwrap();
    assert!(!write_replaygain_tags());
    option.change(1);
    assert!(write_replaygain_tags());
    assert!(option.should_save(KEY, false).unwrap());
    option.restore(true);
    assert!(!write_replaygain_tags());
}

const SCHEMA: &str = r#"<performous>
    <menu><entry name="game"><short>Game</short></entry></menu>
    <entry name="game/level" type="uint" value="0">
        <limits><enum>None</enum><enum>Some</enum><enum>All</enum></limits>
    </entry>
    <entry name="game/delay" type="float" value="0,05">
        <limits min="-1" max="1" step="0.01"/><ui unit=" ms" multiplier="1000"/>
    </entry>
    <entry name="game/on" type="bool" value="false" hidden="true"/>
    <entry name="game/list" type="option_list"><stringvalue>A</stringvalue></entry>
</performous>"#;

#[test]
fn system_and_user_overrides_keep_their_own_reset_values() {
    let mut loader = settings();
    loader.apply(SCHEMA, Layer::Schema).unwrap();
    loader
        .apply(
            r#"<performous>
        <entry name="game/level" type="int" value="1"/>
        <entry name="game/delay" type="float" value="0.75"><limits max="0.8"/></entry>
    </performous>"#,
            Layer::System,
        )
        .unwrap();
    let warnings = loader
        .apply(
            r#"<performous>
        <entry name="game/level" type="uint" value="2"/>
        <entry name="game/delay" type="float" value="NaN"/>
        <entry name="game/missing"/>
        <entry name="game/list" type="option_list"/>
    </performous>"#,
            Layer::User,
        )
        .unwrap();
    assert_eq!(warnings.len(), 3);
    let data = loader;
    assert_eq!(data.menus[0].items, ["game/level", "game/delay", "game/list"]);
    let delay = &data.items["game/delay"];
    assert_eq!(
        (delay.bounds.maximum, delay.multiplier, delay.current.number()),
        (f64::from(0.8f32), 1000.0, 0.75)
    );
    assert_eq!(delay.unit, " ms");
    let level = &data.items["game/level"];
    assert_eq!(
        (level.factory.number(), level.system.number(), level.current.number()),
        (0.0, 1.0, 2.0)
    );
    assert_eq!(level.bounds.maximum, 2.0);
    assert_eq!(level.labels, ["None", "Some", "All"]);
    assert_eq!(data.items["game/list"].current.fields(), fields(&["A"]));
}

#[test]
fn invalid_schema_and_bad_overrides_report_the_source_entry() {
    let mut loader = settings();
    loader.apply(SCHEMA, Layer::Schema).unwrap();
    assert!(loader.apply(SCHEMA, Layer::Schema).unwrap_err().contains("twice"));
    let bad = loader
        .apply(
            "<performous>\n<entry name='game/on' type='string'/></performous>",
            Layer::User,
        )
        .unwrap_err();
    assert!(bad.starts_with("2: Error while reading entry: Entry type mismatch: game/on"));
    assert!(
        settings()
            .apply(
                "<performous><entry name='n' type='int' value='3'/></performous>",
                Layer::Schema
            )
            .unwrap_err()
            .contains("limits missing")
    );
}

#[test]
fn changes_snap_to_step_clamp_and_wrap_without_overflow() {
    assert_eq!(step_integer(-4, 1, 3, -10, 10), 0);
    assert_eq!(step_integer(i32::MAX, 1, 1, 0, i32::MAX), i32::MAX);
    assert_eq!(step_integer(4, 1, 0, 0, 10), 4);
    assert_eq!(step_float(0.06, 1, 0.01, -1.0, 1.0), 0.07);
    assert_eq!(step_option(0, -1, 3), 2);
    assert_eq!(step_option(0, 1, 0), 0);
    assert_eq!(format_number(f64::from(0.06f32), 1000.0, 0.01), "60");
    // The f32 step stays just below 10 after three multiplications.
    assert_eq!(format_number(0.125, 1.0, 0.01), "0.125");
}

#[test]
fn saved_settings_promote_the_selected_option_and_escape_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.xml");
    let entries = [
        Output {
            name: "game/list".into(),
            selection: 1,
            value: Setting::Options(fields(&["A", "B & C", "B & C"])),
        },
        Output {
            name: "game/delay".into(),
            value: Setting::Decimal(0.1),
            ..Output::default()
        },
    ];
    save(&path, &entries).unwrap();
    let xml = std::fs::read_to_string(&path).unwrap();
    assert!(xml.contains("<stringvalue>B &amp; C</stringvalue>\n    <stringvalue>A</stringvalue>"));
    assert_eq!(xml.matches("<stringvalue>").count(), 2);
    assert!(xml.contains("value=\"0.100000\""));
    save(&path, &[]).unwrap();
    assert!(!path.exists());
}

#[test]
fn live_scalar_storage_preserves_both_defaults_and_native_widths() {
    let mut loader = settings();
    loader
        .apply(include_str!("../data/config/schema.xml"), Layer::Schema)
        .unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for entry in loader.items.into_values() {
        let kind = entry.current.kind();
        if !matches!(kind, "int" | "uint" | "bool" | "float") {
            continue;
        }
        seen.insert(kind.to_owned());
        let current = entry.current.number();
        let factory = entry.factory.number();
        // A detached control must not publish the shipped audio defaults
        // over another test's live settings.
        let mut live = Item {
            name: String::new(),
            ..entry
        };
        let stored = |control: &Item| control.stored_value("").unwrap().value.number();
        assert!(live.at_default(true).unwrap());
        assert_eq!(stored(&live), current);
        live.change(1);
        live.make_system();
        live.change(-1);
        live.restore(false);
        assert!(live.at_default(false).unwrap());
        live.restore(true);
        assert_eq!(stored(&live), factory);
    }
    assert_eq!(seen, ["bool", "int", "uint", "float"].map(String::from).into());
    let mut int = blank_item("int");
    int.set_integer(-119).unwrap();
    assert_eq!(int.integer().unwrap(), -119);
    let mut float = blank_item("float");
    float.set_decimal(0.1).unwrap();
    assert_eq!(float.decimal().unwrap(), 0.1_f32);
}

#[test]
fn live_option_lists_wrap_independently_of_clamped_enumerations() {
    let mut count = blank_item("uint");
    for name in ["C", "B", "C"] {
        count.add_enum(name);
    }
    assert_eq!(count.bounds.maximum, 1.);
    assert!(count.select_enum("A").is_err());
    count.select_enum("B").unwrap();
    count.change(1);
    assert_eq!(count.count().unwrap(), 1);
    let mut options = blank_item("option_list");
    entries(&mut options).resize(3, Field::default());
    options.change(-1);
    assert_eq!(options.selection, 2);
    options.change(1);
    assert_eq!(options.selection, 0);
    let live = &mut options;
    entries(live).truncate(2);
    live.select_option(8);
    assert_eq!(live.selection, 1);
    entries(live).clear();
    live.select_option(8);
    assert_eq!(live.selection, 8);
}

#[test]
fn live_text_overrides_keep_the_native_bytes_until_xml_output() {
    let value = |s: &str| Setting::TextList(fields(&[s]));
    let mut live = Item {
        current: value("user"),
        system: value("shared"),
        factory: value("base"),
        ..Default::default()
    };
    assert!(!live.is_default(false));
    live.restore(false);
    assert_eq!(live.current.fields()[0].bytes, b"shared");
    append(&mut live, b"/music/\xff");
    assert!(!live.is_default(false));
    assert!(live.stored_value("paths/songs").is_err());
    live.make_system();
    live.restore(true);
    assert_eq!(live.current.fields()[0].bytes, b"base");
    assert!(live.is_default(true));
    live.restore(false);
    assert_eq!(live.current.fields()[1].bytes, b"/music/\xff");
    assert!(live.is_default(false));
}

#[test]
fn live_schema_values_retain_text_selection_and_numeric_types_on_save() {
    let mut loader = settings();
    loader
        .apply(include_str!("../data/config/schema.xml"), Layer::Schema)
        .unwrap();
    for mut live in loader.items.into_values() {
        let expected = live.current.clone();
        if matches!(&live.current,Setting::Options(fields) if fields.len()>1) {
            live.select_option(1);
        }
        let stored = live.stored_value(&live.name).unwrap();
        assert_eq!(stored.name, live.name);
        assert_eq!(stored.value, expected);
        assert_eq!(stored.selection, usize::from(live.selection));
    }
}

#[test]
fn live_settings_preserve_names_ranges_and_the_two_default_layers() {
    let mut option = Item {
        name: "test/offset".into(),
        unit: " ms".into(),
        multiplier: 1000.,
        bounds: Bounds {
            minimum: -0.5,
            maximum: 0.5,
            step: 0.005,
        },
        factory: Setting::Decimal(0.025),
        current: Setting::Decimal(0.05),
        system: Setting::Decimal(0.05),
        ..Default::default()
    };
    assert_eq!(option.unit, " ms");
    assert_eq!(option.name, "test/offset");
    assert!(option.at_default(false).unwrap());
    assert!(!option.at_default(true).unwrap());
    option.change(1);
    assert_eq!(option.display().unwrap().bytes, b"55");
    assert_eq!(option.display().unwrap().mode, DisplayMode::Number);
    option.restore(true);
    assert_eq!(option.display().unwrap().bytes, b"25");
    option.restore(false);
    assert_eq!(option.display().unwrap().bytes, b"50");
}

#[test]
fn menu_display_uses_enum_labels_and_retains_native_path_bytes() {
    let mut number = blank_item("uint");
    number.add_enum("Low");
    number.add_enum("High");
    number.add_enum("Low");
    number.change(1);
    assert_eq!(number.bounds.maximum, 1.);
    assert_eq!(number.display().unwrap().bytes, b"High");
    assert_eq!(number.display().unwrap().mode, DisplayMode::Literal);
    number.set_count(145).unwrap();
    assert_eq!(number.display().unwrap().bytes, b"145");
    let mut list = blank_item("string_list");
    assert_eq!(list.display().unwrap().mode, DisplayMode::Count);
    append(&mut list, b"a\xff");
    assert_eq!(list.display().unwrap().bytes, b"{a\xff}");
    append(&mut list, b"b");
    assert_eq!(list.display().unwrap().mode, DisplayMode::Count);
    let mut options = blank_item("option_list");
    assert!(!options.at_default(false).unwrap());
    assert!(!options.adjustable());
    append(&mut options, b"first");
    assert!(!options.adjustable());
    append(&mut options, b"second");
    assert!(options.adjustable());
    options.change(1);
    assert_eq!(options.display().unwrap().bytes, b"second");
    let mut flag = blank_item("bool");
    assert!(flag.adjustable());
    assert!(flag.should_save("audio/backend", false).unwrap());
    assert!(flag.should_save("graphic/stereo3d", true).unwrap());
    assert!(!flag.should_save("other", false).unwrap());
    assert_eq!(flag.display().unwrap().mode, DisplayMode::Disabled);
    flag.change(-1);
    assert_eq!(flag.display().unwrap().mode, DisplayMode::Enabled);
}

#[test]
fn save_collects_changes_in_order_and_converts_backend_labels_to_driver_ids() {
    let mut plan = pending_save(false);
    let mut muted = blank_item("bool");
    assert_eq!(plan.add("game/mute", &mut muted, "Auto").unwrap(), Effect::None);
    let mut stereo = blank_item("bool");
    stereo.name = "graphic/stereo3d".into();
    assert!(stereo.needs_previous_label());
    assert_eq!(stereo.menu_change(0, "Disabled"), Effect::Shaders);
    assert!(!stereo.flag().unwrap());
    assert_eq!(stereo.previous, "Disabled");
    assert_eq!(plan.add("graphic/stereo3d", &mut stereo, "Auto").unwrap(), Effect::None);

    let mut backend = blank_item("uint");
    backend.name = "audio/backend".into();
    for label in ["Auto", "ALSA", "Windows WASAPI"] {
        backend.add_enum(label);
    }
    assert!(backend.needs_previous_label());
    assert_eq!(backend.menu_change(1, "Auto"), Effect::None);
    assert_eq!(
        plan.add("audio/backend", &mut backend, "Auto").unwrap(),
        Effect::Restart
    );
    assert_eq!(backend.count().unwrap(), 1);
    assert_eq!(plan.entries().len(), 2);
    assert_eq!(plan.entries()[0].name, "graphic/stereo3d");
    assert_eq!(plan.entries()[1].value.number(), 8.0);
    backend.previous = "ALSA".into();
    assert_eq!(plan.add("audio/backend", &mut backend, "Auto").unwrap(), Effect::None);
    backend.previous.clear();
    assert!(plan.add("audio/backend", &mut backend, "Auto").is_err());
    assert_eq!(plan.entries().len(), 3);
}

#[test]
fn returning_to_the_running_audio_backend_does_not_restart_the_devices() {
    let mut device = blank_item("uint");
    device.name = "audio/backend".into();
    device.add_enum("Auto");
    device.add_enum("PulseAudio");
    device.select_initial("PulseAudio").unwrap();
    device.menu_change(-1, "PulseAudio");
    device.menu_change(1, "Auto");

    let mut plan = pending_save(false);
    assert_eq!(plan.add("audio/backend", &mut device, "Auto").unwrap(), Effect::None);
    assert_eq!(plan.entries()[0].value.number(), 16.);
}

#[test]
fn save_compares_language_to_active_locale_and_uses_factory_for_system_writes() {
    let mut lang = blank_item("uint");
    lang.name = "game/language".into();
    lang.add_enum("Auto");
    lang.add_enum("Dutch");
    lang.previous = "Auto".into();
    assert!(!lang.needs_previous_label());
    assert_eq!(lang.menu_change(1, ""), Effect::Language);
    assert_eq!(lang.previous, "Auto");
    lang.make_system();
    let mut user = pending_save(false);
    assert_eq!(user.add("game/language", &mut lang, "English").unwrap(), Effect::None);
    assert!(user.entries().is_empty());
    let mut system = pending_save(true);
    assert_eq!(
        system.add("game/language", &mut lang, "English").unwrap(),
        Effect::Language
    );
    assert_eq!(system.entries()[0].value.number(), f64::from(language_id("Dutch")));
    assert_eq!(system.add("game/language", &mut lang, "Dutch").unwrap(), Effect::None);
    lang.set_count(1337).unwrap();
    assert_eq!(lang.display().unwrap().bytes, b"Auto");
}

#[test]
fn live_controls_reject_cross_type_and_missing_schema_access() {
    for kind in [
        "",
        "bool",
        "uint",
        "int",
        "float",
        "string",
        "string_list",
        "option_list",
    ] {
        let mut item = blank_item(kind);
        if matches!(kind, "string_list" | "option_list") {
            append(&mut item, b"Test");
        }
        assert_eq!(item.integer().is_ok(), kind == "int");
        assert_eq!(item.count().is_ok(), kind == "uint");
        assert_eq!(item.flag().is_ok(), kind == "bool");
        assert_eq!(item.decimal().is_ok(), kind == "float");
        assert_eq!(item.list().is_ok(), kind == "string_list");
        assert_eq!(item.text().is_ok(), kind == "string");
        assert_eq!(item.selected_option().is_ok(), kind == "option_list");
    }
    let mut missing = blank_item("");
    missing.name = "game/missing".into();
    assert_eq!(
        missing.flag().unwrap_err(),
        "Config item game/missing, requested_type=bool used by Performous but missing from config schema"
    );
    missing = blank_item("uint");
    missing.name = "game/missing".into();
    assert_eq!(
        missing.flag().unwrap_err(),
        "Config item type mismatch: item=game/missing, type=uint, requested=bool"
    );
}

#[test]
fn typed_control_writes_update_the_live_value() {
    let mut count = blank_item("uint");
    let mut number = blank_item("int");
    let mut decimal = blank_item("float");
    let mut flag = blank_item("bool");
    for i in [0, 1, 1000] {
        count.set_count(i).unwrap();
        number.set_integer(i32::from(i)).unwrap();
        assert_eq!(count.count().unwrap(), i);
        assert_eq!(number.integer().unwrap(), i32::from(i));
    }
    for value in [0., 1.1, 1000.] {
        decimal.set_decimal(value).unwrap();
        assert_eq!(decimal.decimal().unwrap(), value);
    }
    for value in [false, true] {
        flag.set_flag(value).unwrap();
        assert_eq!(flag.flag().unwrap(), value);
    }
    let mut text = blank_item("string");
    assert_eq!(text.text().unwrap(), b"");
    text.current = Setting::Text(Field {
        bytes: b"Test".to_vec(),
    });
    assert_eq!(text.text().unwrap(), b"Test");
}

#[test]
fn native_options_clamp_selection_and_preserve_byte_values() {
    for names in [&[][..], &[b"A".as_slice()], &[b"A".as_slice(), b"B", b"C"]] {
        let mut options = blank_item("option_list");
        let mut list = blank_item("string_list");
        for name in names {
            append(&mut options, name);
            append(&mut list, name);
        }
        assert_eq!(options.current.fields(), list.current.fields());
        for index in [0, 1, 2, 1, 0, 3, 9, u16::MAX] {
            options.select_option(index);
            if names.is_empty() {
                assert!(options.selected_option().is_err());
            } else {
                assert_eq!(
                    options.selected_option().unwrap(),
                    names[usize::from(index).min(names.len() - 1)]
                );
            }
        }
    }
}

#[test]
fn dynamic_enums_keep_insertion_order_and_do_not_change_option_selection() {
    let mut item = blank_item("uint");
    assert!(item.name.is_empty() && item.short_desc.is_empty() && item.long_desc.is_empty());
    item.name = "Test/Item".into();
    item.short_desc = "Short".into();
    item.long_desc = "Long".into();
    assert!(item.labels.is_empty());
    for name in ["C", "A", "B"] {
        item.add_enum(name);
    }
    assert_eq!(item.labels, ["C", "A", "B"]);
    for (step, label) in [(0, "C"), (1, "A"), (1, "B"), (1, "B"), (-1, "A"), (-1, "C"), (-1, "C")] {
        if step != 0 {
            item.change(step);
        }
        assert_eq!(item.enum_name(), label);
    }
    item.select_enum("A").unwrap();
    assert_eq!(item.count().unwrap(), 1);
    assert_eq!(item.selection, 0);
    assert_eq!(item.name, "Test/Item");
    assert_eq!(item.short_desc, "Short");
    assert_eq!(item.long_desc, "Long");
}

#[test]
fn live_settings_publish_typed_edits_and_both_default_levels() {
    let before = music_volume(false);
    let mut volume = Item {
        name: "audio/music_volume".into(),
        bounds: Bounds {
            maximum: 100.,
            step: 5.,
            ..Default::default()
        },
        factory: Setting::Count(90),
        system: Setting::Count(80),
        ..blank_item("uint")
    };
    volume.set_count(50).unwrap();
    assert_eq!(music_volume(false), 50);
    volume.set_count(65).unwrap();
    assert_eq!(music_volume(false), 65);
    volume.change(1);
    assert_eq!(music_volume(false), 70);
    volume.restore(false);
    assert_eq!(music_volume(false), 80);
    volume.restore(true);
    assert_eq!(music_volume(false), 90);
    publish("audio/music_volume", f64::from(before));

    let before = normalize_songs();
    let mut normalize = blank_item("bool");
    normalize.name = "audio/normalize_songs".into();
    normalize.set_flag(!before).unwrap();
    assert_eq!(normalize_songs(), !before);
    normalize.set_flag(before).unwrap();
}

#[test]
fn system_promotion_keeps_the_factory_label_and_paths() {
    let mut value = Item {
        name: "test/selector".into(),
        bounds: Bounds {
            step: 1.,
            maximum: 2.,
            ..Default::default()
        },
        labels: vec!["Low".into(), "Medium".into(), "High".into()],
        system: Setting::Count(1),
        current: Setting::Count(2),
        ..blank_item("uint")
    };
    assert_eq!(value.display().unwrap().bytes, b"High");
    assert!(!value.at_default(false).unwrap());
    value.restore(false);
    assert_eq!(value.display().unwrap().bytes, b"Medium");
    assert!(value.at_default(false).unwrap());
    assert!(!value.at_default(true).unwrap());
    value.change(1);
    value.make_system();
    value.restore(true);
    assert_eq!(value.enum_name(), "Low");
    assert!(value.at_default(true).unwrap());
    value.restore(false);
    assert_eq!(value.enum_name(), "High");

    let mut paths = Item {
        factory: Setting::TextList(fields(&["base"])),
        system: Setting::TextList(fields(&["shared"])),
        current: Setting::TextList(fields(&["custom"])),
        ..Default::default()
    };
    assert_eq!(paths.current.fields()[0].bytes, b"custom");
    paths.restore(false);
    assert_eq!(paths.current.fields()[0].bytes, b"shared");
    append(&mut paths, b"local");
    paths.make_system();
    paths.restore(true);
    assert_eq!(paths.current.fields()[0].bytes, b"base");
    assert!(!paths.at_default(false).unwrap());
    paths.restore(false);
    assert_eq!(paths.current.fields().len(), 2);
    assert_eq!(paths.current.fields()[0].bytes, b"shared");
    assert_eq!(paths.current.fields()[1].bytes, b"local");
    assert!(paths.at_default(false).unwrap());
}
