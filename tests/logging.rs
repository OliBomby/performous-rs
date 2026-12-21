use performous::logging::{
    self, ProfileAction,
    types::{Level, System},
};
use std::fs;

#[test]
fn log_flags_after_locale_uppercase_keep_the_legacy_warn_fallback() {
    assert_eq!(logging::level("WARN"), Level::Notice);
    assert_eq!(logging::level("WARNING"), Level::Warning);
    assert_eq!(logging::level("ERROR"), Level::Error);
    assert_eq!(logging::level("OFF"), Level::Off);
    assert_eq!(logging::level("invalid"), Level::Notice);
}

#[test]
fn shutdown_drains_both_files_and_preserves_binary_messages_across_profiler_toggles() {
    use logging::{profile, record, start, stop};
    let root = std::env::temp_dir().join(format!("performous-worker-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let main = root.join("infolog.txt");
    let prof = root.join("profiler.txt");
    let a = main.as_os_str().as_encoded_bytes();
    let b = prof.as_os_str().as_encoded_bytes();
    start(
        a,
        b,
        "Performous",
        "1.3.1",
        "2026/12/14 @ 09:08:07",
        Level::Off,
    )
    .unwrap();
    assert!(logging::active());
    assert_eq!(profile(false), ProfileAction::Stop);
    record(System::PROFILER, Level::Debug, b"clock");
    record(System::SONGS, Level::Debug, b"test\xff\0song");
    record(System::SONGS, Level::Trace, b"filtered");
    assert_eq!(profile(true), ProfileAction::Start);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for _ in 0..900 {
                    record(System::IMAGE, Level::Info, b"painting");
                }
            });
        }
    });
    assert_eq!(profile(true), ProfileAction::Stop);
    record(System::PROFILER, Level::Debug, b"after");
    record(System::AUDIO, Level::Info, b"closed");
    assert!(logging::writing_file());
    stop();
    assert!(!logging::active());
    let original = fs::read(&main).unwrap();
    let info = String::from_utf8_lossy(&original);
    let timing = fs::read_to_string(&prof).unwrap();
    assert_eq!(
        info.lines().next().unwrap(),
        "*************** Performous 1.3.1 starting, 2026/12/14 @ 09:08:07 ***************"
    );
    assert_eq!(info.lines().nth(1).unwrap().len(), 80);
    assert!(info.contains(":::SONGS / DEBUG::: test�\0song"));
    assert!(!info.contains("filtered") && !info.contains("PROFILER"));
    assert!(timing.contains("] [PROFILER] [DEBUG] clock"));
    assert!(timing.contains(":::PROFILER / DEBUG::: after"));
    for text in [info.as_ref(), timing.as_str()] {
        assert_eq!(text.matches(":::IMAGE / INFO::: painting").count(), 3600);
    }
    assert!(info.contains("closed") && !timing.contains("closed"));
    fs::create_dir(root.join("bad")).unwrap();
    start(
        a,
        root.join("bad").as_os_str().as_encoded_bytes(),
        "P",
        "V",
        "T",
        Level::Off,
    )
    .unwrap();
    assert_eq!(profile(true), ProfileAction::Unavailable);
    stop();
    assert!(
        fs::read_to_string(&main)
            .unwrap()
            .contains("Cannot start logging to")
    );
    assert_eq!(fs::read(root.join("infolog.1.txt")).unwrap(), original);
    start(a, b, "P", "V", "T", Level::Off).unwrap();
    logging::finish();
    let notice = format!("More details might be available in {}", main.display());
    assert!(fs::read_to_string(&main).unwrap().contains(&notice));
    start(a, b, "P", "V", "T", Level::Off).unwrap();
    assert!(logging::fatal(b"failure \xff"));
    assert!(!logging::active());
    let messages = fs::read(&main).unwrap();
    let error = b"Fatal error, exception=failure \xff";
    let offset = messages
        .windows(error.len())
        .position(|msg| msg == error)
        .unwrap();
    assert!(String::from_utf8_lossy(&messages[offset..]).contains(&notice));
    assert!(!logging::fatal(b"no logger"));
    fs::remove_dir_all(&root).unwrap();
}
