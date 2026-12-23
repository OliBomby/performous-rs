use performous::{
    devices::{
        assignment,
        types::{Action, Device, Route},
    },
    input::types::NavButton as B,
    menu::{
        settings_key,
        types::{Shortcut, Style},
    },
};

fn devices() -> Vec<Device> {
    vec![
        Device {
            id: 8,
            index: 17,
            name: "USB 1".into(),
            flex: "USB".into(),
            inputs: 2,
            outputs: 2,
        },
        Device {
            id: 5,
            index: 9,
            name: "Input".into(),
            flex: "Input".into(),
            inputs: 1,
            outputs: 0,
        },
        Device {
            id: 11,
            index: 6,
            name: "Output".into(),
            flex: "Output".into(),
            inputs: 0,
            outputs: 2,
        },
    ]
}

fn route(index: i32, name: &str) -> Route {
    Route {
        index,
        name: name.into(),
    }
}

#[test]
fn shared_device_uses_separate_streams_and_flexible_name() {
    let mut ui = assignment(devices(), vec!["blue".into(), "red".into()]);
    assert!(ui.load(&[route(17, "red"), route(17, "OUT"), route(17, "blue")]));
    assert_eq!(
        ui.config(),
        ["dev=\"USB\" mics=blue,red", "dev=\"USB\" out=2"]
    );
    assert!(!ui.incompatible(&ui.config()));
    assert!(ui.incompatible(&["dev=a mics=blue".into(), "dev=b mics=blue,red".into()]));
    assert!(ui.incompatible(&["dev=a out=2".into(), "dev=b out=1".into()]));
    assert!(!ui.incompatible(&["mics=blue,blue".into()]));
    assert!(ui.load(&[route(6, "OUT"), route(9, "red"), route(17, "blue")]));
    assert_eq!(
        ui.config(),
        [
            "dev=\"USB\" mics=blue",
            "dev=\"Input\" mics=red",
            "dev=\"Output\" out=2"
        ]
    );
    assert!(!ui.load(&[route(6, "OUT")]));
    assert_eq!(ui.config(), ["dev=\"Output\" out=2"]);
}

#[test]
fn unassigned_row_wraps_and_the_selected_column_controls_dimming() {
    let mut ui = assignment(devices(), vec!["blue".into()]);
    let grid = ui.grid();
    assert_eq!(grid.rows[0].label, "USB 1 (2 in, 2 out)");
    assert_eq!(grid.rows[1].label, "Input (1 in)");
    assert_eq!(grid.rows[2].label, "Output (2 out)");
    assert_eq!(grid.rows[1].alpha, 0.5);
    assert_eq!(grid.rows[2].alpha, 1.0);
    assert!(grid.channels[0].selected);
    assert_eq!(grid.channels[0].y, 0.18);
    ui.navigate(B::Up);
    assert_eq!(ui.grid().channels[0].y, ui.grid().rows[2].y);
    ui.navigate(B::Down);
    assert!(ui.config().is_empty());
    ui.navigate(B::Down);
    assert_eq!(ui.grid().channels[0].y, ui.grid().rows[0].y);
    ui.navigate(B::Right);
    ui.navigate(B::Right);
    assert!(ui.grid().channels[1].selected);
    assert_eq!(ui.grid().rows[1].alpha, 1.0);
    assert_eq!(ui.grid().rows[2].alpha, 0.5);
    assert_eq!(ui.navigate(B::Start), Action::Save);
}

#[test]
fn every_device_is_selectable_with_a_single_channel() {
    let mut ui = assignment(devices(), vec![]);
    ui.navigate(B::Up);
    assert_eq!(ui.config(), ["dev=\"Output\" out=2"]);
    ui.navigate(B::Down);
    assert!(ui.config().is_empty());
    ui.navigate(B::Down);
    ui.navigate(B::Down);
    assert_eq!(ui.config(), ["dev=\"Input\" out=2"]);
    ui.navigate(B::Down);
    assert_eq!(ui.config(), ["dev=\"Output\" out=2"]);
}

#[test]
fn no_devices_and_reset_shortcuts() {
    let mut ui = assignment(Vec::new(), vec![]);
    assert_eq!(ui.navigate(B::Up), Action::Idle);
    assert_eq!(ui.navigate(B::Start), Action::Idle);
    assert_eq!(ui.navigate(B::Cancel), Action::Cancel);
    assert_eq!(ui.navigate(B::Pause), Action::Pause);
    let game = performous::game::desktop();
    let key = |code, mods| {
        settings_key(
            Style::Audio,
            0,
            &game.screen_input(0x300, code, mods, 0xc0, &[]),
        )
    };
    let reset = key(21, 0x240);
    assert_eq!(reset.action, Shortcut::Reset);
    assert!(reset.system);
    assert_eq!(key(22, 0x40).action, Shortcut::Ignore);
}

#[test]
fn command_line_quotes_channels_and_duplicate_keys() {
    use performous::devices::parse;
    let req = parse(r#"out=1 dev="Studio A=1" mics="blue,,red," rate= 44100 in=1 out=2"#).unwrap();
    assert_eq!(req.name, "Studio A=1");
    assert_eq!(req.inputs, 4);
    assert_eq!(req.outputs, 2);
    assert_eq!(req.rate, 44100);
    assert_eq!(req.mics, ["blue", "", "red"]);
    assert_eq!(parse("mics=").unwrap().inputs, 0);
    assert_eq!(parse("mics=*").unwrap().rate, 48000);
    assert_eq!(parse("in=2147483647").unwrap().mics.len(), 0);
    for line in [
        "=123",
        "key value",
        "unknown=2",
        "in=-1",
        "out=2foo",
        "in=2147483647 mics=blue",
        "rate=-1",
    ] {
        assert!(parse(line).is_err(), "{line}");
    }
}

#[test]
fn flexible_names_and_channel_capacity_respect_enumeration_order() {
    use performous::devices::{enumerate, parse};
    let names = [
        "front",
        "USB (hw:3,1)",
        "USB (hw:4,2)",
        "USB",
        "USB (hw:3,1)",
        "Virtual (1) (2)",
        "dmix",
    ];
    let catalog = enumerate(
        names
            .iter()
            .enumerate()
            .map(|(i, name)| Device {
                id: i as i32,
                index: (i + 10) as i32,
                name: (*name).into(),
                inputs: 2,
                outputs: if i == 3 { 0 } else { 2 },
                ..Device::default()
            })
            .collect(),
    );
    assert_eq!(catalog.len(), 5);
    assert_eq!(catalog[0].flex, "USB (hw:,1)");
    assert_eq!(catalog[1].flex, "USB (hw:,2)");
    assert_eq!(catalog[3].flex, "USB (hw:3,1)");
    assert_eq!(catalog[4].flex, "Virtual");
    assert_eq!(parse("dev=USB mics=red").unwrap().select(&catalog), 2);
    assert_eq!(parse("dev=USB out=2").unwrap().select(&catalog), 0);
    assert_eq!(parse("dev=USB out=2 in=1").unwrap().select(&catalog), 2);
    assert_eq!(parse("dev=hw:,2").unwrap().select(&catalog), 1);
    assert_eq!(parse("out=4").unwrap().select(&catalog), catalog.len());
}

#[test]
fn only_successful_opens_reserve_microphones_and_stereo_playback() {
    use performous::devices::{parse, streams};
    let mut opened = streams();
    let a = opened.route(&parse("out=1 mics=blue,,blue,red").unwrap(), 3);
    assert!(!a.playback);
    assert_eq!(a.mics.iter().map(|m| m.channel).collect::<Vec<_>>(), [0, 3]);
    let b = opened.route(&parse("out=2 mics=red,green,yellow").unwrap(), 3);
    assert!(b.playback);
    assert_eq!(b.mics.len(), 1);
    assert_eq!(b.mics[0].name, "green");
    assert_eq!(b.mics[0].channel, 1);
    let c = opened.route(&parse("out=2 mics=aqua").unwrap(), 3);
    assert!(!c.playback);
    assert!(c.mics.is_empty());
}

#[test]
fn device_selector_follows_the_center_of_the_selected_icon() {
    use performous::textures::layout;
    let ui = assignment(devices(), vec!["blue".into()]);
    let grid = ui.grid();
    let mut mic = layout(2.);
    let mut output = layout(0.5);
    let mut selector = layout(1.);
    let mut background = layout(1.);
    grid.size_icons(&mut mic, &mut output);
    assert_eq!((mic.width, output.width), (grid.width, grid.width));
    assert!(grid.size_rows(&mic, &mut background, &mut selector));
    assert_eq!(background.height, mic.height * 0.9);
    assert_eq!(selector.width, mic.width * 1.75);
    grid.channels[0].place(&mut output, &mut selector, 0.75);
    let selected = (output.center_x(), output.center_y(0.75));
    assert_eq!((selector.x, selector.y), selected);
    grid.channels[1].place(&mut mic, &mut selector, 0.75);
    assert_eq!((selector.x, selector.y), selected);
}
