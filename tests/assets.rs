use performous::assets::{backgrounds, read_file, roots, types::Name};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Temp(PathBuf);

impl Temp {
    fn new() -> Temp {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "performous-assets-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Temp(path)
    }

    fn put(&self, file: &str) -> PathBuf {
        let mut path = self.0.clone();
        path.extend(file.split('/'));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file.as_bytes()).unwrap();
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}

#[test]
fn expands_only_leading_components_in_the_order_of_the_previous_search_path() {
    let a = PathBuf::from("a");
    let b = PathBuf::from("b");
    let search = roots(Path::new("user"), vec![a.clone().into(), b.clone().into()]).unwrap();
    assert_eq!(
        search.expand(b"~/songs").unwrap(),
        [Name::from(Path::new("user").join("songs"))]
    );
    assert_eq!(
        search.expand(b"DATADIR/songs").unwrap(),
        [Name::from(a.join("songs")), Name::from(b.join("songs"))]
    );
    assert_eq!(
        search.expand(b"abc/DATADIR").unwrap()[0].bytes,
        b"abc/DATADIR"
    );
    assert_eq!(search.expand(b"~name").unwrap()[0].bytes, b"~name");
    let dirs = search
        .directories(
            Path::new("home"),
            Path::new("share"),
            vec![PathBuf::from("DATADIR/demo").into()],
        )
        .unwrap();
    assert_eq!(dirs[0].bytes, b"home");
    assert_eq!(dirs[1].bytes, b"share");
    assert_eq!(
        &dirs[dirs.len() - 2..],
        [Name::from(a.join("demo")), Name::from(b.join("demo"))]
    );
}

#[test]
fn selected_theme_beats_default_and_web_assets_follow_the_theme_root() {
    let a = Temp::new();
    let b = Temp::new();
    let search = roots(Path::new(""), vec![a.0.clone().into(), b.0.clone().into()]).unwrap();
    let default = a.put("themes/default/card.svg");
    a.put("themes/Été/www/card.svg");
    let selected = b.put("themes/Été/card.svg");
    let script = a.put("themes/Été/www/js/app.js");
    a.put("app.js");
    assert_eq!(
        search
            .themes()
            .unwrap()
            .iter()
            .map(|n| n.bytes.as_slice())
            .collect::<Vec<_>>(),
        [b"default".as_slice(), "Été".as_bytes()]
    );
    let result = search.lookup("Été", b"card.svg").unwrap();
    assert_eq!(result.found, Name::from(selected));
    assert!(result.tried.is_empty());
    assert_eq!(
        search.lookup("other", b"card.svg").unwrap().found,
        Name::from(default)
    );
    let web = search.lookup("Été", b"app.js").unwrap();
    assert_eq!(web.found, Name::from(script));
    assert_eq!(
        read_file(&web.found.bytes).unwrap(),
        "themes/Été/www/js/app.js".as_bytes()
    );
    assert!(search.lookup("Été", bytes(&a.0)).is_err());
    let missing = search.lookup("Été", b"missing").unwrap();
    assert!(missing.found.bytes.is_empty());
    assert_eq!(missing.tried.len(), 9);
    assert!(read_file(bytes(&a.0)).is_err());
    assert!(read_file(bytes(&a.0.join("missing"))).is_err());
}

#[test]
fn font_discovery_is_recursive_and_takes_the_first_file_per_basename() {
    let a = Temp::new();
    let b = Temp::new();
    let first = a.put("themes/default/fonts/nested/face.ttf");
    b.put("themes/default/fonts/face.ttf");
    let last = b.put("fonts/last.ttf");
    let search = roots(Path::new(""), vec![a.0.clone().into(), b.0.clone().into()]).unwrap();
    assert_eq!(
        search.files("default", b"fonts").unwrap(),
        [
            Name::from(first.parent().unwrap().to_owned()),
            Name::from(first),
            Name::from(last)
        ]
    );
}

#[test]
fn background_worker_hands_off_once_then_preincrements_and_wraps() {
    let dir = Temp::new();
    let search = roots(Path::new(""), vec![dir.0.clone().into()]).unwrap();
    let mut empty = backgrounds(&search).unwrap();
    assert!(empty.collect_ready().is_empty());
    assert!(empty.advance().is_empty());
    drop(empty);
    for f in [
        "a.PNG",
        "b.jPeG",
        "c.weBP",
        "nested/d.SvG",
        "nested/e.jpg",
        "song.ogg",
        "bad.png~",
    ] {
        dir.put(&format!("backgrounds/{f}"));
    }
    let mut list = backgrounds(&search).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let order = loop {
        let ready = list.collect_ready();
        if !ready.is_empty() {
            assert_eq!(ready.len(), 5);
            break ready.iter().map(|v| v.bytes.clone()).collect::<Vec<_>>();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    };
    for i in 1..=12 {
        assert!(list.collect_ready().is_empty());
        assert_eq!(list.advance(), order[i % 5]);
    }
    for _ in 0..10 {
        drop(backgrounds(&search).unwrap());
    }
}

#[cfg(unix)]
#[test]
fn unix_resource_names_retain_non_utf8_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let dir = Temp::new();
    let name = b"\xff.png";
    let file = dir.0.join(std::ffi::OsStr::from_bytes(name));
    fs::write(&file, b"data").unwrap();
    let search = roots(Path::new(""), vec![dir.0.clone().into()]).unwrap();
    assert_eq!(
        search.lookup("default", name).unwrap().found.bytes,
        bytes(&file)
    );
}

#[test]
fn profiler_rotates_five_generations_and_truncates_the_live_file() {
    use performous::logging::open_log;
    let temp = Temp::new();
    let live = temp.0.join("profiler.txt");
    for id in 0..7 {
        fs::write(&live, [id]).unwrap();
        drop(open_log(bytes(&live), b"header", false).unwrap());
        assert_eq!(fs::read(&live).unwrap(), b"header\n");
    }
    for i in 1..=5 {
        let data = fs::read(temp.0.join(format!("profiler.{i}.txt"))).unwrap();
        assert_eq!(data, [7 - i]);
    }
    assert!(!temp.0.join("profiler.6.txt").exists());
}

#[test]
fn file_time_labels_keep_the_install_folder_and_respect_component_boundaries() {
    let tmp = Temp::new();
    let base = dunce::canonicalize(&tmp.0).unwrap().join("game");
    let child = tmp.put("game/music/first/song.txt");
    let next = tmp.put("game/music/second/song.txt");
    let outside = tmp.put("game-extra/music/song.txt");
    let mut names = performous::assets::LogPaths::new(&base);
    assert_eq!(names.folder(bytes(&base)), Name::from(base.clone()));
    for (file, name) in [(child, "first"), (next, "second")] {
        assert_eq!(
            names.folder(bytes(file.parent().unwrap())),
            Name::from(Path::new("game").join("music").join(name))
        );
    }
    let external = outside.parent().unwrap();
    assert_eq!(
        names.folder(bytes(external)),
        Name::from(dunce::canonicalize(external).unwrap())
    );
    assert_eq!(names.folder(bytes(&base.join("missing"))), Name::default());
    assert_eq!(names.folder(b"track"), Name::default());
}

#[cfg(unix)]
#[test]
fn file_time_labels_recheck_links_on_each_sort_and_keep_native_bytes() {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let tmp = Temp::new();
    let base = dunce::canonicalize(&tmp.0).unwrap();
    let link = base.join("library");
    let leaf = std::ffi::OsStr::from_bytes(b"song\xff");
    for parent in ["one", "two"] {
        fs::create_dir_all(base.join(parent).join(leaf)).unwrap();
        symlink(parent, &link).unwrap();
        let mut names = performous::assets::LogPaths::new(&base);
        let relative = Path::new(base.file_name().unwrap()).join(parent).join(leaf);
        assert_eq!(names.folder(bytes(&link.join(leaf))), Name::from(relative));
        assert_eq!(names.folder(bytes(&link)), Name::default());
        fs::remove_file(&link).unwrap();
    }
}

#[test]
fn song_folders_keep_system_priority_and_repeated_roots() {
    let name = |path: &str| Name::from(PathBuf::from(path));
    let search = roots(Path::new("user"), vec![name("first"), name("second")]).unwrap();
    let mut system = vec![name("DATADIR/songs"), name("local")];
    let mut user = vec![name("~/songs"), name("local")];
    let folders = search.song_folders(&system, &user).unwrap();
    system.clear();
    user.clear();
    assert_eq!(
        folders,
        [
            Name::from(Path::new("first").join("songs")),
            Name::from(Path::new("second").join("songs")),
            name("local"),
            Name::from(Path::new("user").join("songs")),
            name("local"),
        ]
    );
    assert!(search.song_folders(&[], &[]).unwrap().is_empty());
}

#[test]
fn rotating_desktop_log_keeps_five_backups_and_preserves_binary_messages() {
    use performous::logging::open_log;
    let temp = Temp::new();
    let live = temp.0.join("é/infolog.txt");
    for id in 0..7 {
        let mut log = open_log(bytes(&live), b"header\n", true).unwrap();
        log.record(&[id, 0xff]).unwrap();
        log.flush().unwrap();
        assert_eq!(
            fs::read(&live).unwrap(),
            [b"header\n\n".as_slice(), &[id, 0xff]].concat()
        );
    }
    for i in 1..=5 {
        let data = fs::read(live.with_extension(format!("{i}.txt"))).unwrap();
        assert_eq!(&data[8..], &[6 - i, 0xff]);
    }
    assert!(!live.with_extension("6.txt").exists());
}

#[test]
fn blocked_log_rotation_leaves_the_live_file_intact() {
    use performous::logging::open_log;
    let temp = Temp::new();
    let live = temp.put("infolog.txt");
    fs::create_dir(live.with_extension("1.txt")).unwrap();
    assert!(open_log(bytes(&live), b"header", true).is_err());
    assert_eq!(fs::read(&live).unwrap(), b"infolog.txt");
}

#[test]
fn size_rollover_happens_after_three_mib_only_for_the_main_log() {
    use performous::logging::open_log;
    let temp = Temp::new();
    for rolling in [true, false] {
        let live = temp.0.join(if rolling {
            "infolog.txt"
        } else {
            "profiler.txt"
        });
        let mut log = open_log(bytes(&live), b"header", rolling).unwrap();
        log.record(&vec![42; 3 * 1024 * 1024]).unwrap();
        let backup = live.with_extension("1.txt");
        assert!(!backup.exists());
        log.record(b"end").unwrap();
        log.flush().unwrap();
        assert_eq!(backup.exists(), rolling);
        if rolling {
            assert_eq!(fs::read(live).unwrap(), b"header\nend");
        }
    }
}

#[cfg(windows)]
#[test]
fn windows_reader_without_delete_sharing_keeps_its_log() {
    use performous::logging::open_log;
    use std::os::windows::fs::OpenOptionsExt;
    let temp = Temp::new();
    let live = temp.put("infolog.txt");
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(3) // FILE_SHARE_READ | FILE_SHARE_WRITE
        .open(&live)
        .unwrap();
    assert!(open_log(bytes(&live), b"header", true).is_err());
    drop(reader);
    assert_eq!(fs::read(&live).unwrap(), b"infolog.txt");
    drop(open_log(bytes(&live), b"header", true).unwrap());
    assert_eq!(
        fs::read(live.with_extension("1.txt")).unwrap(),
        b"infolog.txt"
    );
}

#[test]
fn search_roots_resolve_existing_prefixes_and_keep_the_first_occurrence() {
    use performous::assets::resolve_roots;
    let temp = Temp::new();
    let dir = dunce::canonicalize(&temp.0).unwrap();
    let name = |s: &str| Name::from(temp.0.join(s));
    let roots = resolve_roots(vec![
        name(""),
        name("missing/../data"),
        name("data"),
        name("data/"),
        name("nested/data/.."),
        name("./"),
    ])
    .unwrap();
    let expected = vec![
        Name::from(dir.clone()),
        Name::from(dir.join("data")),
        Name::from(dir.join("data").join("")),
        Name::from(dir.join("nested").join("")),
    ];
    assert_eq!(roots, expected);
}

#[cfg(unix)]
#[test]
fn search_roots_follow_links_before_normalizing_the_missing_tail() {
    use performous::assets::resolve_roots;
    let temp = Temp::new();
    let target = temp.0.join("real/a");
    fs::create_dir_all(&target).unwrap();
    std::os::unix::fs::symlink(&target, temp.0.join("link")).unwrap();
    let names = ["link/../absent", "link/b/../../absent", "real/absent"];
    let result = resolve_roots(names.map(|s| Name::from(temp.0.join(s))).into()).unwrap();
    assert_eq!(
        result,
        [Name::from(
            dunce::canonicalize(temp.0.join("real"))
                .unwrap()
                .join("absent")
        )]
    );
}

#[test]
fn displayed_paths_keep_basenames_and_shorten_installed_files() {
    use performous::assets::display_path;
    let temp = Temp::new();
    let base = dunce::canonicalize(&temp.0).unwrap();
    let base_bytes = base.as_os_str().as_encoded_bytes();
    let label = |input: &Path| display_path(input.as_os_str().as_encoded_bytes(), &base).unwrap();
    assert_eq!(label(Path::new("")).bytes, b"<blank>");
    assert_eq!(label(Path::new("file.txt")).bytes, b"file.txt");
    assert_eq!(label(Path::new(".")).bytes, b".");
    assert_eq!(label(&base).bytes, base_bytes);
    let rel = PathBuf::from(base.file_name().unwrap()).join("missing");
    assert_eq!(
        label(&base.join("missing").join("")),
        Name::from(rel.join(""))
    );
    assert_eq!(label(&base.join("missing")), Name::from(rel));
    let outside = base.parent().unwrap().join("elsewhere");
    assert_eq!(label(&outside), Name::from(outside.clone()));
}
