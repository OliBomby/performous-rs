use performous::cli::{
    argument, button, hat, keycode, parse,
    types::{JoystickTest, Options},
};

fn args(args: &[&str]) -> Options {
    parse(args.iter().map(|s| argument(s.as_bytes())).collect())
}

#[cfg(unix)]
#[test]
fn version_identifies_the_rust_port() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_performous"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        concat!("Performous ", env!("PERFORMOUS_VERSION"), " (Rust)\n").as_bytes()
    );
}

#[test]
fn short_groups_long_prefixes_and_repeated_values_keep_order() {
    let p = args(&[
        "-v?ltrace",
        "--audioh",
        "--js",
        "--audio",
        "out=2",
        "one",
        "--audio=mics=red",
        "--songd=two",
        "--songl",
        "list",
        "--",
        "-v",
        "three",
    ]);
    assert!(p.version && p.help && p.audiohelp && p.jstest && !p.failed);
    assert_eq!(p.log.bytes, b"trace");
    assert_eq!(p.songlist.bytes, b"list");
    assert_eq!(p.devices, [argument(b"out=2"), argument(b"mics=red")]);
    assert_eq!(
        p.folders,
        [
            argument(b"one"),
            argument(b"two"),
            argument(b"-v"),
            argument(b"three")
        ]
    );
}

#[test]
fn unknown_option_prints_help_and_wins_over_duplicates() {
    let p = args(&["--version", "-v", "-hx"]);
    assert!(!p.failed && p.help && !p.version);
    assert_eq!(p.diagnostic, b"unrecognised option '-hx'\n\n");
    let p = args(&["-h", "-?"]);
    assert!(p.help && !p.failed);
    assert!(args(&["-hh"]).failed);
}

#[test]
fn boost_diagnostics_and_next_token_rules() {
    for (input, message) in [
        (
            "--song",
            "option '--song' is ambiguous and matches '--songdir', and '--songlist'",
        ),
        (
            "--aud=x",
            "option '--aud=x' is ambiguous and matches '--audio', and '--audiohelp'",
        ),
        (
            "--log=",
            "the argument for option '--log' should follow immediately after the equal sign",
        ),
        ("--hel=x", "option '--help' does not take any arguments"),
        (
            "-vhhl",
            "the required argument for option '--log' is missing",
        ),
        (
            "-vv",
            "option '--version' cannot be specified more than once",
        ),
    ] {
        let p = args(&[input]);
        assert!(p.failed);
        assert_eq!(
            p.diagnostic,
            format!("Error parsing program options. Exception={message}\n").as_bytes()
        );
    }
    assert!(args(&["--log", "-v"]).failed);
    assert_eq!(args(&["--log", "--version"]).log.bytes, b"--version");
    assert_eq!(args(&["--log", "-vh"]).log.bytes, b"-vh");
    assert_eq!(args(&["-l=info"]).log.bytes, b"=info");
    assert_eq!(
        parse(vec![argument(b"song\xff")]).folders[0].bytes,
        b"song\xff"
    );
}

#[test]
fn joystick_output_filters_only_consecutive_identical_motion() {
    assert_eq!(
        keycode(4, "A", 0xffff),
        "Keyboard key=4(A), modifier=CTRL+SHIFT+ALT+GUI."
    );
    assert_eq!(
        keycode(0, "", 0x3000),
        "Keyboard key=0(UNKNOWN), modifier=NONE."
    );
    let mut tester = JoystickTest::default();
    assert_eq!(tester.motion(0, 0, 0), "Joy ID=0, axis=0, value=0.");
    assert_eq!(button(1, 2, 1), "Joy ID=1, button=2, state=1.");
    assert_eq!(hat(1, 2, 9), "Joy ID=1, hat=2, value=9.");
    assert!(tester.motion(0, 0, 0).is_empty());
    assert!(!tester.motion(1, 0, 0).is_empty());
    assert!(!tester.motion(0, 0, 0).is_empty());
    assert_eq!(
        tester.motion(0, 1, -32768),
        "Joy ID=0, axis=1, value=-32768."
    );
}

#[test]
fn shared_joystick_samples_retain_raw_values_and_suppress_release_messages() {
    use performous::input::{
        joystick_button, joystick_hat, joystick_motion,
        types::{JoyEvent, JoyKind as J},
    };
    let mut tester = JoystickTest::default();
    let mut sample = JoyEvent {
        kind: J::Press,
        instance: -7,
        index: 255,
        value: 1,
    };
    for (kind, raw, expected, message) in [
        (
            J::Press,
            1,
            joystick_button(-7, 255, true, 8050),
            "Joy ID=-7, button=255, state=1.",
        ),
        (J::Release, 0, joystick_button(-7, 255, false, 8050), ""),
        (
            J::Axis,
            i16::MIN,
            joystick_motion(-7, 255, i16::MIN, 8050),
            "Joy ID=-7, axis=255, value=-32768.",
        ),
        (
            J::Hat,
            9,
            joystick_hat(-7, 255, 9, 8050),
            "Joy ID=-7, hat=255, value=9.",
        ),
        (
            J::Axis,
            i16::MIN,
            joystick_motion(-7, 255, i16::MIN, 8050),
            "",
        ),
    ] {
        sample.kind = kind;
        sample.value = raw;
        let event = sample.input(8050).unwrap();
        assert_eq!(event.source, expected.source);
        assert_eq!(event.hw, expected.hw);
        assert_eq!(event.value.to_bits(), expected.value.to_bits());
        assert_eq!(event.time, 8050);
        assert_eq!(tester.joystick(sample), message);
    }
    sample.kind = J::Other;
    assert!(sample.input(8050).is_none());
    assert_eq!(tester.joystick(sample), "");
}
