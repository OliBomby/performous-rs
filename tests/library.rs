#[path = "library/midi.rs"]
mod midi_files;

use performous::library::{Cached, Event, read_cache, save_cache, scan, types::Header};
use serde_json::Value;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn cache_write_leaves_prior_runs_temporary_files_alone() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("songs.json");
    let pid = std::process::id();
    let files = [
        format!("songs.json.{pid}.tmp"),
        format!("songs.json.{pid}.1.tmp"),
    ];
    for file in &files {
        fs::write(dir.path().join(file), "old data").unwrap();
    }
    save_cache(&path, Vec::new()).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"[]");
    for file in files {
        assert_eq!(fs::read(dir.path().join(file)).unwrap(), b"old data");
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
}

#[test]
fn cached_preview_preserves_automatic_and_explicit_start_times() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("songs.json");
    for (cue, band, expected) in [
        (f64::NAN, false, 30.),
        (f64::NAN, true, 5.),
        (0., false, 0.),
        (12.5, false, 12.5),
    ] {
        let header = Header {
            filename: if band { "song.ini" } else { "song.txt" }.into(),
            preview_start: cue,
            ..Default::default()
        };
        save_cache(&file, vec![header]).unwrap();
        let mut chart = read_cache(&file).unwrap().songs[0].restore(0);
        assert_eq!(chart.needs_preview_duration(), cue.is_nan() && !band);
        assert_eq!(chart.timeline.preview_start(band, 180.), expected);
    }
}

#[test]
fn legacy_cache_fields_and_precise_timestamps_round_trip() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("songs.json");
    let path = file.to_str().unwrap();
    assert!(read_cache(path).unwrap().songs.is_empty());
    let h = Header {
        folder: "Café".into(),
        filename: "Café/song.ini".into(),
        info: performous::charts::types::SongInfo {
            title: "唱歌".into(),
            year: 1975,
            video_gap: -0.00333333333333333,
            ..Default::default()
        },
        status: 2,
        preview_start: f64::NAN,
        mtime: -4_712_358_900_012_345_678,
        vocals: 3,
        drums: true,
        guitars: true,
        has_bpm: true,
        bpm: 142.5,
        music: std::array::from_fn(|i| format!("audio{i}.ogg")),
        ..Default::default()
    };
    save_cache(path, vec![h]).unwrap();
    let text = fs::read_to_string(path).unwrap();
    assert!(text.starts_with("[\n    {\n        \"bass\": \"audio6.ogg\","));
    let json: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json[0]["bpm"], 142.5);
    assert_eq!(json[0]["guitarRhythm"], "audio13.ogg");
    assert_eq!(json[0]["vocalsBacking"], "audio3.ogg");
    assert!(json[0].get("previewStart").is_none());
    assert!(json[0].get("artist").is_none());
    assert_eq!(json[0]["keyboardTracks"], false);
    assert_eq!(json[0]["collateByTitleOnly"], "");
    let cache = read_cache(path).unwrap();
    assert_eq!(cache.skipped, 0);
    let song = &cache.songs[0];
    assert_eq!(song.info.title, "唱歌");
    assert_eq!(song.mtime, -4_712_358_900_012_345_678);
    assert_eq!(song.info.video_gap, -0.00333333333333333);
    assert_eq!(song.music, std::array::from_fn(|i| format!("audio{i}.ogg")));
    assert_eq!(song.vocals, 3);
    assert!(song.preview_start.is_nan());
    assert_eq!(song.status, 1);
    save_cache(path, vec![]).unwrap();
    assert_eq!(fs::read_to_string(path).unwrap(), "[]");
}

#[test]
fn cache_keys_use_last_values_and_skip_non_object_rows() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("songs.json");
    fs::write(
        &file,
        br#"[
        [], [true, {"extra":2}], false, -1, 2, 0.1, "string", null,
        {"txtFile": "a", "year": "bad", "year": 2008, "bpm": 120, "bpm": 130.5},
        {"txtFile": "b", "title": "first", "title": null},
        {"txtFile": "c", "extra": [{"nested": true}], "collateByTitle": null}
    ]"#,
    )
    .unwrap();
    let cache = read_cache(file).unwrap();
    assert_eq!(cache.skipped, 9);
    assert_eq!(cache.songs.len(), 2);
    assert_eq!(cache.songs[0].info.year, 2008);
    assert_eq!(cache.songs[0].bpm, 130.5);
    assert!(cache.songs[0].has_bpm);
    assert_eq!(cache.songs[1].filename, "c");
    assert!(!cache.songs[1].has_bpm);
}

#[test]
fn malformed_entries_do_not_poison_neighbors_or_expand_absurd_track_counts() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("songs.json");
    let path = file.to_str().unwrap();
    fs::write(
        path,
        r#"[
      {"txtFile":"ok.txt","loadStatus":2,"duration":2.5},
      {"txtFile":"neg.txt","vocalTracks":-1},
      {"txtFile":"huge.txt","vocalTracks":18446744073709551615},
      {"txtFile":"wrong.txt","music":null,"bpm":"not a number"},
      null, {},
      {"txtFile":"still.txt","loadStatus":-1}
    ]"#,
    )
    .unwrap();
    let cache = read_cache(path).unwrap();
    assert_eq!(cache.skipped, 5);
    assert_eq!(cache.songs.len(), 2);
    assert_eq!(cache.songs[0].status, 1);
    assert_eq!(cache.songs[0].duration, 2.5);
    assert_eq!(cache.songs[1].status, -1);
    fs::write(path, "[{").unwrap();
    assert!(read_cache(path).is_err());
}

#[test]
fn walk_recognizes_the_original_names_and_depth_limit() {
    let dir = tempdir().unwrap();
    for file in [
        "song.INI",
        "track.TxT",
        "NOTES.XML",
        "dance.SM",
        "._meta.txt",
        ".#copy.sm",
        "not_song.ini",
        "xnotes.xml",
        "title.txt.bak",
        "song.ogg",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    let mut folder = dir.path().to_path_buf();
    for i in 1..=11 {
        folder.push("sub");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join(format!("song{i}.txt")), "").unwrap();
    }
    let scanner = scan(dir.path()).unwrap();
    let (mut charts, mut ignored, mut depth) = (0, 0, 0);
    for entry in scanner {
        match entry.unwrap() {
            Event::File(_) => charts += 1,
            Event::Ignored(_) => ignored += 1,
            Event::DepthLimit(_) => depth += 1,
            Event::Continue => (),
        }
    }
    assert_eq!((charts, ignored, depth), (14, 2, 1));
}

#[cfg(unix)]
#[test]
fn directory_symlinks_preserve_duplicates_and_stop_at_ten() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("song.ini"), "").unwrap();
    std::os::unix::fs::symlink(dir.path(), dir.path().join("same")).unwrap();
    let mut scanner = scan(dir.path()).unwrap();
    let mut count = 0;
    for _ in 0..15 {
        match scanner.next().transpose().unwrap() {
            Some(Event::File(_)) => count += 1,
            Some(Event::DepthLimit(_)) => (),
            None => {
                assert_eq!(count, 11);
                return;
            }
            event => panic!("unexpected {event:?}"),
        }
    }
    panic!("failed to stop following directory links");
}

#[test]
fn folder_picker_follows_native_name_order_and_hidden_setting() {
    let dir = tempdir().unwrap();
    for name in ["z", "z2", "A", ".hidden", "Cø", "日本語"] {
        fs::create_dir(dir.path().join(name)).unwrap();
    }
    fs::write(dir.path().join("file.txt"), "").unwrap();
    let root = dir.path();
    let names = |hidden| {
        performous::library::folders(root, hidden)
            .unwrap()
            .into_iter()
            .map(|folder| folder.into_string().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(false), ["A", "Cø", "z", "z2", "日本語"]);
    assert_eq!(names(true), [".hidden", "A", "Cø", "z", "z2", "日本語"]);
    let missing = dir.path().join("missing");
    assert!(performous::library::folders(&missing, true).is_err());
}

#[cfg(unix)]
#[test]
fn folder_picker_preserves_unix_bytes_and_skips_broken_links() {
    use std::os::unix::{ffi::OsStrExt, fs::symlink};
    let dir = tempdir().unwrap();
    let name = std::ffi::OsStr::from_bytes(b"\xfe");
    fs::create_dir(dir.path().join(name)).unwrap();
    symlink("missing", dir.path().join("broken")).unwrap();
    symlink(dir.path(), dir.path().join("loop")).unwrap();
    let names = performous::library::folders(dir.path(), false).unwrap();
    assert_eq!(names.len(), 2);
    assert_eq!(names[0], "loop");
    assert_eq!(names[1], name);
}

#[test]
fn media_priority_explicit_paths_and_fallbacks() {
    use performous::library::{discover, types::MediaPath};
    let dir = tempdir().unwrap();
    for file in [
        "album.png",
        "X [CO].JPG",
        "file.bg.webp",
        "a.mp4",
        "z.mkv",
        "notes.MID",
        "z.mid",
        "Drums_1.ogg",
        "Drums_2.ogg",
        "drums_3.aac",
        "drums_4.opus",
        "keys.m4a",
        "preview.mp3",
        "rhythm.ogg",
        "Vocals_1.ogg",
        "vocals.ogg",
        "vocals_2.ogg",
        "song.ogg",
        "z.ogg",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    let mut fields = std::array::from_fn::<_, 17, _>(|_| MediaPath { bytes: &[] });
    let missing = dir.path().join("missing.avi");
    fields[2].bytes = missing.as_os_str().as_encoded_bytes();
    let result = discover(dir.path().as_os_str().as_encoded_bytes(), &fields).unwrap();
    assert_eq!(result.missing.len(), 1);
    assert_eq!(result.missing[0].slot, 2);
    assert_eq!(result.missing[0].file, fields[2].bytes);
    for (slot, name) in [
        (0, "album.png"),
        (1, "file.bg.webp"),
        (3, "notes.MID"),
        (4, "preview.mp3"),
        (6, "rhythm.ogg"),
        (7, "Drums_1.ogg"),
        (8, "Drums_2.ogg"),
        (9, "drums_3.aac"),
        (10, "drums_4.opus"),
        (11, "keys.m4a"),
        (14, "Vocals_1.ogg"),
        (15, "vocals_2.ogg"),
        (16, "song.ogg"),
    ] {
        assert_eq!(
            result.found.iter().find(|f| f.slot == slot).unwrap().file,
            dir.path().join(name).as_os_str().as_encoded_bytes()
        );
    }
    assert!(result.found.iter().all(|asset| asset.slot != 2));
}

#[test]
fn media_candidates_use_the_last_extension_and_keep_original_names() {
    use performous::library::{discover, types::MediaPath};
    let dir = tempdir().unwrap();
    for file in [
        "Song Name [co].WeBp",
        "Z.BG.JpEg",
        "notes.mID",
        "background.Avi",
        "gUiTaR.OGG",
        "A Song.OpUs",
        "another.txt",
        "Z.mov.tmp",
        "Z.mid.bak",
        "Z.Guitar.wav",
        "Z.ogg.bak",
        "Z.png~",
        "no-extension",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    let fields = std::array::from_fn::<_, 17, _>(|_| MediaPath { bytes: &[] });
    let result = discover(dir.path().as_os_str().as_encoded_bytes(), &fields).unwrap();
    assert_eq!(result.found.len(), 6);
    for (asset, (slot, file)) in result.found.iter().zip([
        (0, "Song Name [co].WeBp"),
        (1, "Z.BG.JpEg"),
        (2, "background.Avi"),
        (3, "notes.mID"),
        (5, "gUiTaR.OGG"),
        (16, "A Song.OpUs"),
    ]) {
        assert_eq!(asset.slot, slot);
        assert_eq!(
            asset.file,
            dir.path().join(file).as_os_str().as_encoded_bytes()
        );
    }
}

#[test]
fn chart_open_errors_have_no_line_number() {
    use performous::library::{empty_chart, types::ParseReport};
    let dir = tempdir().unwrap();
    let file = dir.path().join("song.txt");
    let mut chart = empty_chart(0);
    chart.filename = file.clone();
    let mut report = ParseReport::default();
    assert_eq!(
        chart.read_source(&mut report).err().as_deref(),
        Some("Could not open song file")
    );
    assert_eq!(report.line, 0);

    fs::write(file, "short").unwrap();
    assert_eq!(
        chart.read_source(&mut report).err().as_deref(),
        Some("Does not look like a song file (wrong size)")
    );
    assert_eq!(report.line, 1);
}

#[test]
fn chart_read_size_and_format_precedence() {
    use performous::charts::{format, read_chart, types::Format};
    let dir = tempdir().unwrap();
    let file = dir.path().join("song.txt");
    let path = file.as_path();
    for len in [0, 9, 10, 100000, 100001] {
        fs::write(&file, vec![b'a'; len]).unwrap();
        assert_eq!(read_chart(path).is_ok(), (10..=100000).contains(&len));
    }
    assert_eq!(format(b"<?", "<?xml").unwrap(), Format::Xml);
    assert_eq!(format(b"", "#TITLE:test;\n").unwrap(), Format::Sm);
    assert_eq!(format(b"", "#TITLE:test\n;\n[song]").unwrap(), Format::Txt);
    assert_eq!(format(b"", "intro\n[song]\n").unwrap(), Format::Ini);
    assert!(format(b"", "#ARTIST:foo\0").is_err());
}

#[cfg(unix)]
#[test]
fn exported_cover_resolves_relative_to_the_songlist_even_after_reexport() {
    use performous::library::{export_songs, types::ExportSong};
    let root = tempdir().unwrap();
    let dest = root.path().join("export");
    let folder = dest.to_str().unwrap().as_bytes();
    for name in ["first.png", "replacement.png"] {
        let cover = root.path().join(name);
        fs::write(&cover, name).unwrap();
        let song = ExportSong {
            cover: cover.to_str().unwrap().as_bytes().to_vec(),
            ..Default::default()
        };
        let errors = export_songs(folder, &[song]).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        let xml = fs::read_to_string(dest.join("songlist.xml")).unwrap();
        assert!(xml.contains("<cover>covers/0001.jpg</cover>"));
        assert_eq!(fs::read_link(dest.join("covers/0001.jpg")).unwrap(), cover);
    }
}

#[test]
fn songlist_export_keeps_the_xml_layout_and_supplied_sort_keys() {
    use performous::library::{export_songs, types::ExportSong};
    let root = tempdir().unwrap();
    let folder = root.path().to_str().unwrap().as_bytes();
    let song = ExportSong {
        artist_key: "Band,The__Song".into(),
        title_key: "Song__Band,The".into(),
        artist: "The Band".into(),
        title: "A & B".into(),
        cover: Vec::new(),
    };
    assert!(export_songs(folder, &[song]).unwrap().is_empty());
    assert!(root.path().join("covers").is_dir());
    let path = root.path().join("songlist.xml");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<songlist size="1">
  <song num="1">
    <collate>
      <artist>Band,The__Song</artist>
      <title>Song__Band,The</title>
    </collate>
    <artist>The Band</artist>
    <title>A &amp; B</title>
  </song>
</songlist>
"#
    );
    export_songs(folder, &[]).unwrap();
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .ends_with("<songlist size=\"0\"/>\n")
    );
}

#[test]
fn refresh_keeps_last_duplicate_and_does_not_replace_cache_on_shutdown() {
    use performous::library::{progress, refresh};
    let temp = tempdir().unwrap();
    let path = temp.path().join("songs.json");
    let file = path.to_str().unwrap();
    let state = progress();
    assert!(state.start());
    let mut scan = refresh(2);
    for index in [41, 12] {
        scan.remember(
            Header {
                filename: "曲/a.txt".into(),
                mtime: -42,
                ..Default::default()
            },
            index,
        );
    }
    let Some(Cached::Saved {
        header,
        random_index,
    }) = scan.lookup("曲/a.txt".as_bytes())
    else {
        panic!("expected cached header");
    };
    assert_eq!(*random_index, 12);
    assert_eq!(header.mtime, -42);
    assert!(scan.lookup(b"\xff.txt").is_none());
    scan.capture(Header {
        filename: "old.txt".into(),
        ..Default::default()
    });
    scan.save(file, &state).unwrap();
    state.finish();
    assert!(state.start());
    let mut next = refresh(0);
    next.capture(Header {
        filename: "partial.txt".into(),
        ..Default::default()
    });
    state.cancel();
    next.save(file, &state).unwrap();
    state.finish();
    assert!(!state.take_notice());
    assert_eq!(read_cache(file).unwrap().songs[0].filename, "old.txt");
}

#[test]
fn overlapping_reloads_and_consuming_completion_from_two_readers() {
    let state = performous::library::progress();
    assert!(!state.done());
    for _ in 0..3 {
        assert!(state.start());
        assert!(!state.start());
        assert!(state.running());
        assert!(!state.take_notice());
        state.finish();
        let notices = std::thread::scope(|s| {
            let other = s.spawn(|| state.take_notice());
            u8::from(state.take_notice()) + u8::from(other.join().unwrap())
        });
        assert_eq!(notices, 1);
        assert!(state.done());
    }
}

#[test]
fn library_clear_invalidates_view_even_when_the_new_scan_is_empty() {
    let store = performous::library::store();
    store.clear();
    assert!(store.changed());
    assert!(store.snapshot().is_empty());
    assert!(store.changed());
    assert!(store.read_changes().is_empty());
    assert!(!store.changed());
}

#[test]
fn folder_menu_keeps_parent_and_settings_when_the_directory_disappears() {
    use performous::library::{directory, types::FolderAction as A};
    let temp = tempdir().unwrap();
    let base = temp.path();
    let path = temp.path().join("Sub");
    fs::create_dir(&path).unwrap();
    fs::create_dir(path.join("Music")).unwrap();
    fs::create_dir(path.join(".Hidden")).unwrap();
    let name = path.as_path();
    let menu = directory(name, base, false, false);
    assert!(menu.warning.is_empty());
    assert_eq!(
        menu.rows.iter().map(|r| r.action).collect::<Vec<_>>(),
        [A::Show, A::Add, A::Parent, A::Child]
    );
    assert_eq!(menu.rows[2].path, base);
    assert_eq!(menu.rows[3].path, path.join("Music"));
    assert_eq!(menu.activation(1, true), A::Refresh);
    assert_eq!(menu.activation(1, false), A::Add);
    let menu = directory(name, base, true, true);
    assert_eq!(menu.rows.len(), 5);
    assert_eq!(menu.rows[0].action, A::Hide);
    assert_eq!(menu.activation(1, false), A::Refresh);
    assert_eq!(menu.activation(1, true), A::Remove);
    fs::remove_dir_all(&path).unwrap();
    let missing = directory(name, base, true, true);
    assert!(!missing.warning.is_empty());
    assert_eq!(missing.rows.len(), 3);
    assert_eq!(missing.rows[2].path, base);
    assert_eq!(directory(name, Path::new(""), false, false).rows.len(), 2);
    assert_eq!(directory(name, name, false, false).rows.len(), 2);
}

#[test]
fn live_header_moves_chart_strings_and_preserves_cache_and_web_identity() {
    use performous::{
        charts::{ini_header, types::SongInfo},
        web::snapshot,
    };

    let mut meta = ini_header("[song]\nname = Niño\nartist = L'été\ngenre = Folk\ndelay = -400\nvideo_start_time = 1500\ncover = sleeve.png\n", &mut 0).unwrap();
    let mut info = SongInfo {
        version: "v1".into(),
        ..SongInfo::default()
    };
    let title = meta.title.as_ptr();
    info.take_metadata(&mut meta);
    assert_eq!(title, info.title.as_ptr());
    assert_eq!(info.version, "v1");
    assert_eq!(meta.cover, "sleeve.png");
    assert_eq!(info.start, -0.4);
    assert_eq!(info.video_gap, 1.5);
    assert_eq!(info.description(), "Niño  by  L'été");
    let mut expected = "Niño\nL'été\nFolk\n\n".as_bytes().to_vec();
    expected.extend_from_slice(b"music/\xff");
    assert_eq!(info.search_text(b"music/\xff"), expected);

    let remote = snapshot(&info, true, 3.5);
    assert!(remote.matches(&info));
    assert!(remote.error);
    assert_eq!(remote.duration, 3.5);
    info.genre.clear();
    assert!(remote.matches(&info));
    info.provider.push('x');
    assert!(!remote.matches(&info));
    assert_eq!(remote.provided_by, "");
}

#[test]
fn dropping_live_notes_keeps_the_header_and_tempo_for_the_next_take() {
    let source = Header {
        drums: true,
        keyboard: true,
        vocals: 2,
        dance: true,
        preview_start: 4.25,
        duration: 123.5,
        has_bpm: true,
        bpm: 142.6251,
        ..Default::default()
    };
    let mut chart = source.restore(17);
    chart.mtime = -185;
    chart.info.title = "Folk".into();
    chart.timeline.beats = vec![2., 4.];
    chart.drop_notes();
    assert_eq!(chart.cached_duration(), 123.5);
    assert_eq!(chart.timeline.beats, [2., 4.]);
    let header = chart.cache_header().unwrap();
    assert_eq!(header.duration, 0.);
    assert_eq!(header.info.title, "Folk");
    assert_eq!(header.mtime, -185);
    assert_eq!(header.status, 1);
    assert_eq!(header.vocals, 2);
    assert!(header.keyboard && header.drums && !header.guitars && header.dance);
    assert!(header.has_bpm);
    assert_eq!(header.bpm, 15. / (15. / f64::from(source.bpm as f32)));
    assert_eq!(header.preview_start, source.preview_start);
}

#[test]
fn chart_state_survives_detection_errors_and_repeated_play() {
    use performous::{
        charts::types::Format,
        library::{empty_chart, types::LoadStatus},
    };
    let mut chart = empty_chart(23);
    assert_eq!(chart.status, LoadStatus::Unloaded);
    assert_eq!(chart.format, Format::Unknown);
    assert_eq!(chart.detect(b"#TITLE:A", "#TITLE:A").unwrap(), Format::Txt);
    assert!(chart.detect(b"bad", "bad").is_err());
    assert_eq!(chart.format, Format::Txt);
    chart.finish_header();
    assert_eq!(chart.status, LoadStatus::Header);
    chart.has_bre = true;
    chart.set_broken(true);
    for _ in 0..2 {
        chart.status = LoadStatus::Full;
        chart.add_warning("first");
        chart.add_warning("second");
        assert_eq!(chart.warnings, "first\nsecond");
        chart.drop_notes();
        assert_eq!(chart.status, LoadStatus::Header);
        assert!(chart.warnings.is_empty());
        assert!(chart.is_broken() && chart.has_bre);
        assert_eq!(chart.random_index, 23);
    }
    chart.status = LoadStatus::ParserError;
    chart.finish_header();
    let cached = chart.cache_header().unwrap();
    assert_eq!(cached.status, -1);
    let restored = cached.restore(42);
    assert_eq!(restored.status, LoadStatus::ParserError);
    assert_eq!(restored.random_index, 42);
}

#[test]
fn sort_keys_keep_delimiters_and_native_filename_bytes() {
    let mut chart = performous::library::empty_chart(0);
    chart.info.artist = "The A__B".into();
    chart.info.title = "Été".into();
    chart.collate(b"A__B,The", "Été".as_bytes(), "曲/song.ini".as_bytes());
    let saved = chart.cache_header().unwrap();
    assert_eq!(saved.artist_only, "A__B,The");
    assert_eq!(saved.title_only, "Été");
    assert_eq!(saved.by_artist, "A__B,The__Été__曲/song.ini");
    assert_eq!(saved.by_title, "Été__A__B,The__曲/song.ini");
    chart.cover.bytes = b"\xff.jpg".to_vec();
    let row = chart.export_row().unwrap();
    chart.cover.bytes.clear();
    assert_eq!(row.artist, "The A__B");
    assert_eq!(row.artist_key, saved.by_artist);
    assert_eq!(row.title_key, saved.by_title);
    assert_eq!(row.cover, b"\xff.jpg");
    chart.collate(b"A", b"B", b"\xff.txt");
    assert_eq!(chart.cache.by_title(), b"B__A__\xff.txt");
    assert!(chart.cache_header().is_err());
    assert!(chart.export_row().is_err());
}

#[test]
fn music_cache_preserves_slots_and_sorted_empty_tracks() {
    let names = [
        "background",
        "Instrumental",
        "Vocals",
        "Vocals backing",
        "Preview",
        "Guitar",
        "Bass",
        "Drums",
        "Drums snare",
        "Drums cymbals",
        "Drums toms",
        "Keyboard",
        "Coop guitar",
        "Rhythm guitar",
    ];
    let mut header = Header::default();
    for (i, slot) in header.music.iter_mut().enumerate() {
        if i != 5 {
            *slot = format!("{i}.ogg");
        }
    }
    let chart = header.restore(7);
    for (name, slot) in names.into_iter().zip(&header.music) {
        assert_eq!(chart.music.track(name), slot.as_bytes());
    }
    assert_eq!(chart.music.stems.len(), 14);
    assert!(
        chart
            .music
            .stems
            .windows(2)
            .all(|pair| pair[0].name < pair[1].name)
    );
    assert_eq!(chart.cache_header().unwrap().music, header.music);
    let mut copy = chart.music.clone();
    assert!(copy.same_files(&chart.music));
    copy.set_track("Vocals", b"lead.ogg");
    assert!(!copy.same_files(&chart.music));
    assert_eq!(copy.stems.len(), 14);
}

#[test]
fn discovery_reserves_explicit_audio_before_matching_stem_names() {
    for (tag, name, file) in [
        ("MP3", "background", "vocals.ogg"),
        ("INSTRUMENTAL", "Instrumental", "guitar.ogg"),
        ("VOCALS", "Vocals", "bass.ogg"),
    ] {
        let dir = tempdir().unwrap();
        let root = dir.path().as_os_str().as_encoded_bytes();
        fs::write(dir.path().join(file), "").unwrap();
        let mut chart = performous::library::empty_chart(0);
        let text = format!("#TITLE:T\n#ARTIST:A\n#BPM:120\n#{tag}:{file}\n: 0 1 4 hi\nE");
        chart.read_txt_header(&text, root, &mut 0, false).unwrap();
        for _ in 0..2 {
            chart.discover_media(root).unwrap();
            let active: Vec<_> = chart
                .music
                .stems
                .iter()
                .filter(|s| !s.file.is_empty())
                .map(|s| s.name.as_str())
                .collect();
            assert_eq!(active, [name], "{file}");
        }
    }
}

#[test]
fn discovery_reserves_audio_by_file_identity() {
    let dir = tempdir().unwrap();
    let folder = dir.path().join("Album");
    fs::create_dir(&folder).unwrap();
    let root = folder.as_os_str().as_encoded_bytes();
    let vocals = folder.join("vocals.ogg");
    fs::write(&vocals, "").unwrap();
    fs::hard_link(&vocals, folder.join("guitar.ogg")).unwrap();
    // Discovery discards preview tracks, so a preview alias must not
    // prevent the real stem from being chosen.
    fs::hard_link(&vocals, folder.join("preview.ogg")).unwrap();
    fs::write(folder.join("bass.ogg"), "").unwrap();
    let mut chart = performous::library::empty_chart(0);
    let text = "#TITLE:T\n#ARTIST:A\n#BPM:120\n#MP3:../Album/vocals.ogg\n: 0 1 4 hi\nE";
    chart.read_txt_header(text, root, &mut 0, false).unwrap();
    chart.discover_media(root).unwrap();
    assert!(chart.music.track("Vocals").is_empty());
    assert!(chart.music.track("Guitar").is_empty());
    assert!(!chart.music.track("Bass").is_empty());
    assert_eq!(
        chart.music.backing_audio(),
        folder
            .join("../Album/vocals.ogg")
            .as_os_str()
            .as_encoded_bytes()
    );

    let mut automatic = performous::library::empty_chart(0);
    automatic.discover_media(root).unwrap();
    assert!(!automatic.music.track("Guitar").is_empty());
    assert!(automatic.music.track("Vocals").is_empty());
    assert!(automatic.music.backing_audio().is_empty());
}

#[test]
fn scanned_music_keeps_explicit_stems_and_retires_preview() {
    use performous::library::types::{MediaPath, Music};
    let dir = tempdir().unwrap();
    for file in [
        "song.ogg",
        "preview.mp3",
        "drums_3.ogg",
        "guitar_coop.ogg",
        "guitar_rhythm.ogg",
        "vocals_2.ogg",
        "other.mp3",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    let mut music = Music::default();
    let explicit = dir.path().join("other.mp3");
    music.set_track("Vocals", explicit.as_os_str().as_encoded_bytes());
    let fields = std::array::from_fn::<_, 4, _>(|_| MediaPath { bytes: &[] });
    let discovered = music
        .discover(dir.path().as_os_str().as_encoded_bytes(), &fields)
        .unwrap();
    assert!(discovered.found.iter().any(|a| a.slot == 4));
    assert_eq!(music.stems.len(), 13);
    assert!(music.track("Preview").is_empty());
    for (name, file) in [
        ("background", "song.ogg"),
        ("Drums cymbals", "drums_3.ogg"),
        ("Coop guitar", "guitar_coop.ogg"),
        ("Rhythm guitar", "guitar_rhythm.ogg"),
        ("Vocals backing", "vocals_2.ogg"),
        ("Vocals", "other.mp3"),
    ] {
        assert_eq!(
            music.track(name),
            dir.path().join(file).as_os_str().as_encoded_bytes()
        );
    }
}

#[cfg(unix)]
#[test]
fn music_opens_native_names_and_checks_utf8_at_cache_write() {
    let mut chart = performous::library::empty_chart(0);
    chart.music.set_track("background", b"song\xff.ogg");
    assert_eq!(chart.music.track("background"), b"song\xff.ogg");
    assert!(chart.cache_header().is_err());
}

#[test]
fn explicit_and_discovered_media_survive_cache_and_export() {
    use performous::{charts::types::Metadata, library::empty_chart};
    let dir = tempdir().unwrap();
    let root = dir.path().as_os_str().as_encoded_bytes();
    for file in [
        "song.ogg",
        "my clip.avi",
        "z.mp4",
        "cover.png",
        "背景.jpg",
        "notes.mid",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    let mut meta = Metadata {
        title: "Test".into(),
        audio: "song.ogg".into(),
        video: "my clip.avi".into(),
        background: dir.path().join("背景.jpg").to_str().unwrap().into(),
        preview_start: 17.5,
        video_gap: 1.25,
        ..Default::default()
    };
    let mut chart = empty_chart(0);
    chart.import_metadata(root, &mut meta).unwrap();
    assert_eq!(chart.info.title, "Test");
    assert_eq!(chart.timeline.preview, 17.5);
    assert_eq!(chart.info.video_gap, 1.25);
    let result = chart.discover_media(root).unwrap();
    assert_eq!(result.missing.len(), 0);
    assert_eq!(result.found.len(), 2);
    let cached = chart.cache_header().unwrap();
    let restored = cached.restore(9);
    for (name, file) in [
        (&restored.cover, "cover.png"),
        (&restored.background, "背景.jpg"),
        (&restored.video, "my clip.avi"),
        (&restored.midi, "notes.mid"),
    ] {
        assert_eq!(
            name.bytes,
            dir.path().join(file).as_os_str().as_encoded_bytes()
        );
    }
    assert_eq!(restored.export_row().unwrap().cover, restored.cover.bytes);
    assert_eq!(
        restored.music.backing_audio(),
        dir.path().join("song.ogg").as_os_str().as_encoded_bytes()
    );
}

#[test]
fn missing_explicit_movie_is_reported_without_picking_a_different_movie() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("other.avi"), "").unwrap();
    let missing = dir.path().join("specified.avi");
    let mut chart = performous::library::empty_chart(0);
    chart.video.bytes = missing.as_os_str().as_encoded_bytes().to_vec();
    let result = chart
        .discover_media(dir.path().as_os_str().as_encoded_bytes())
        .unwrap();
    assert_eq!(result.missing.len(), 1);
    assert_eq!(result.missing[0].file, chart.video.bytes);
    assert_eq!(chart.video.bytes, missing.as_os_str().as_encoded_bytes());
}

#[cfg(windows)]
#[test]
fn windows_media_resolves_drive_relative_root_relative_and_absolute_names() {
    use performous::{charts::types::Metadata, library::empty_chart};
    let mut chart = empty_chart(0);
    let mut meta = Metadata {
        cover: r"\images\pic.jpg".into(),
        background: r"D:background.jpg".into(),
        video: r"E:\images\film.avi".into(),
        ..Default::default()
    };
    chart.import_metadata(br"C:\Songs\Demo", &mut meta).unwrap();
    assert_eq!(chart.cover.bytes, br"C:\images\pic.jpg");
    assert_eq!(chart.background.bytes, br"D:\Songs\Demo\background.jpg");
    assert_eq!(chart.video.bytes, br"E:\images\film.avi");
}

#[test]
fn midi_browser_and_gameplay_use_the_same_chart_and_reopen_the_file() {
    use performous::{library::empty_chart, midi};
    let dir = tempdir().unwrap();
    let file = dir.path().join("notes.mid");
    let mut chart = empty_chart(17);
    chart.midi.bytes = file.as_os_str().as_encoded_bytes().to_vec();
    chart.info.start = 0.125;
    chart.timeline.initial_bpm(90., 1.).unwrap();
    chart.band.add_header("Drums");
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
    let mut track = vec![];
    for _ in 0..4 {
        track.extend([0, 0x90, 60, 100, 48, 60, 0]);
    }
    track.extend([1, 0xff, 0x2f, 0]);
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    fs::write(&file, bytes).unwrap();
    assert_eq!(midi::read_header(&mut chart).unwrap(), 120.);
    assert_eq!(chart.timeline.tempos.len(), 1);
    assert_eq!(chart.timeline.tempos[0].begin, 0.);
    assert_eq!(chart.timeline.tempos[0].step, 0.125);
    assert!(!chart.band.has("Drums"));
    assert!(chart.band.has("Guitar"));
    assert!(chart.band.parts[0].frets.is_empty());
    let mut notes = midi::read_notes(&mut chart).unwrap();
    assert_eq!(chart.timeline.beats, [0.125, 0.625, 1.125, 1.625]);
    assert!(chart.band.parts.is_empty());
    assert_eq!(notes.finish_instruments(&mut chart), 0);
    assert_eq!(chart.band.parts[0].frets[0].notes.len(), 4);
    fs::write(&file, b"bad").unwrap();
    assert!(midi::read_notes(&mut chart).is_err());
    assert!(chart.band.parts.is_empty());
}

#[test]
fn live_stepmania_discards_header_steps_and_installs_notes_on_demand() {
    use performous::library::{empty_chart, types::LoadStatus};
    let text = "#TITLE:T;\n#ARTIST:A;\n#BPMS:0=120;\n#NOTES:\ndance-single:\nname:\nEasy:\n1:\n0:\n1000\n0100\n;\n";
    let mut chart = empty_chart(0);
    chart.read_sm(text, b".", &mut 0).unwrap();
    assert_eq!(chart.status, LoadStatus::Header);
    assert_eq!(chart.info.title, "T");
    assert!(chart.dance.tracks[0].arrows.is_empty());
    assert!(chart.timeline.beats.is_empty());
    chart.timeline.prepare_tempos().unwrap();
    chart.read_sm(text, b".", &mut 0).unwrap();
    assert_eq!(chart.dance.tracks[0].arrows.len(), 2);
    assert_eq!(chart.status, LoadStatus::Full);
    assert!(!chart.timeline.beats.is_empty());
}

#[test]
fn live_xml_combines_both_unmodified_voices_before_normalization() {
    use performous::library::{empty_chart, types::LoadStatus};
    let text = r#"<MELODY Resolution="Demisemiquaver" Tempo="75">
<!--Artist: A--><!--Title: B-->
<TRACK Name="P1" Artist="A"><SENTENCE Singer="Solo 1"><NOTE MidiNote="55" Duration="6" Lyric="a"/></SENTENCE></TRACK>
<TRACK Name="P2" Artist="B"><SENTENCE Singer="Solo 2"><NOTE MidiNote="0" Duration="6" Lyric=""/><NOTE MidiNote="56" Duration="3" Lyric="b"/></SENTENCE></TRACK>
</MELODY>"#;
    let mut chart = empty_chart(0);
    chart.read_xml_header(text, "Together").unwrap();
    chart.finish_header();
    chart.read_xml_notes(text, &mut Vec::new()).unwrap();
    assert_eq!(chart.status, LoadStatus::Full);
    assert_eq!(chart.vocals.tracks.len(), 3);
    let joint = &chart.vocals.named("Together").line;
    assert!(joint.text.contains('a'));
    assert!(joint.text.contains('b'));

    let mut cached = chart.cache_header().unwrap().restore(9);
    cached.drop_notes();
    cached.read_xml_notes(text, &mut Vec::new()).unwrap();
    assert_eq!(cached.vocals.tracks.len(), 3);
    for (original, restored) in chart.vocals.tracks.iter().zip(&cached.vocals.tracks) {
        assert_eq!(original.id, restored.id);
        assert_eq!(original.name, restored.name);
        assert_eq!(original.line.text, restored.line.text);
    }

    // Sorting the menu must not reassign the melodies to different singers.
    let lower = text.replace("Name=\"P", "Name=\"p");
    chart.read_xml_header(&lower, "Together").unwrap();
    chart.read_xml_notes(&lower, &mut Vec::new()).unwrap();
    assert_eq!(chart.vocals.named("Together").line.text, "a b ");
    assert_eq!(chart.vocals.named("p1").line.text, "a ");
    assert_eq!(chart.vocals.named("p2").line.text, "b ");
}

#[test]
fn live_txt_declared_players_are_independent_across_both_passes() {
    use performous::library::empty_chart;
    let input = "#ARTIST:A\n#TITLE:T\n#BPM:120\n#P1:A\n#P2:B\n#duetsingerp3:C\n#P4:D\n#P9:Unused\n\
                 P1\n: 0 2 9 a\nP2\n: 0 2 9 b\nP3:\n: 0 2 9 c\nP 4\n: 0 2 9 d\nE";
    let mut chart = empty_chart(0);
    chart.read_txt_header(input, b".", &mut 0, false).unwrap();
    assert_eq!(chart.vocals.tracks.len(), 5);
    assert_eq!(chart.vocals.named("P3").name, "C");
    chart.finish_header();
    let mut cached = chart.cache_header().unwrap().restore(0);
    for chart in [&mut chart, &mut cached] {
        let mut line = 0;
        let meta = chart
            .read_txt_header(input, b".", &mut line, false)
            .unwrap();
        let lyrics = chart.read_txt_notes(input, &meta, &mut line).unwrap();
        chart.install_lyrics(lyrics, &mut Vec::new()).unwrap();
        assert_eq!(chart.vocals.tracks.len(), 4);
        for (id, name, text) in [
            ("Vocals", "A", "a"),
            ("Duet singer", "B", "b"),
            ("P3", "C", "c"),
            ("P4", "D", "d"),
        ] {
            let part = chart.vocals.named(id);
            assert_eq!(part.id, id);
            assert_eq!(part.name, name);
            assert_eq!(part.line.text, text);
        }
    }
}

#[test]
fn live_txt_undeclared_markers_are_masks_even_with_named_singers() {
    use performous::library::{empty_chart, types::LoadStatus};
    let input = "#VERSION:1.0.0\n#P3:C\n#BPM:120\n\
                 P3\n: 0 2 9 c\nP5\n: 4 3 10 b\nP 10\n: 9 2 4 a\nP15\n: 12 2 12 d\nE";
    let mut chart = empty_chart(0);
    chart.status = LoadStatus::Header;
    let meta = chart.read_txt_header(input, b".", &mut 0, false).unwrap();
    let lyrics = chart.read_txt_notes(input, &meta, &mut 0).unwrap();
    chart.install_lyrics(lyrics, &mut Vec::new()).unwrap();
    assert_eq!(chart.vocals.tracks.len(), 4);
    for (id, text) in [
        ("Vocals", "bd"),
        ("Duet singer", "ad"),
        ("P3", "cbd"),
        ("P4", "ad"),
    ] {
        let part = chart.vocals.named(id);
        assert_eq!(part.line.text, text, "{id}");
        assert_eq!(part.high, 12.0, "{id}");
    }
}

#[test]
fn live_txt_preserves_duet_ids_and_discards_empty_singer_slots() {
    use performous::library::{empty_chart, types::LoadStatus};
    let mut chart = empty_chart(0);
    for (body, expected) in [
        ("P1\n: 0 2 9 a\nP 2\nR 4 3 10 b\nP3\nG 9 2 4 c\nE", 3),
        (": 0 2 9 a\nE", 1),
    ] {
        chart.status = LoadStatus::Header;
        let input = format!("#ARTIST:A\n#TITLE:T\n#BPM:120\n{body}");
        let mut line = 0;
        let meta = chart
            .read_txt_header(&input, b".", &mut line, false)
            .unwrap();
        let lyrics = chart.read_txt_notes(&input, &meta, &mut line).unwrap();
        chart.install_lyrics(lyrics, &mut Vec::new()).unwrap();
        assert_eq!(chart.status, LoadStatus::Full);
        assert_eq!(chart.vocals.tracks.len(), expected);
        if expected == 3 {
            assert_eq!(chart.vocals.named("Both singers").id, "Both singers");
        }
    }
}

#[test]
fn refresh_visits_repeated_roots_in_order_and_stops_before_the_next_file() {
    use performous::library::{progress, types::Cache};
    let temp = tempdir().unwrap();
    let root = temp.path();
    let filename = root.join("notes.xml");
    fs::write(&filename, "").unwrap();
    fs::write(root.join("._chart.txt"), "").unwrap();
    let state = progress();
    assert!(state.start());
    let data = Cache {
        songs: [19, 42]
            .map(|mtime| Header {
                filename: filename.to_str().unwrap().into(),
                mtime,
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    let mut random = 0;
    let mut scan = state.index_cache(data, || {
        random += 1;
        random
    });
    assert_eq!(random, 2);
    for _ in 0..2 {
        let mut files = 0;
        let mut ignored = 0;
        scan.walk(root, &state, |entry, cached, rows| {
            match entry {
                Event::File(_) => {
                    files += 1;
                    let Some(Cached::Saved {
                        header,
                        random_index,
                    }) = cached
                    else {
                        panic!("expected cached header");
                    };
                    assert_eq!(*random_index, 2);
                    assert_eq!(header.mtime, 42);
                    rows.push(Header {
                        filename: header.filename.clone(),
                        ..Default::default()
                    });
                }
                Event::Ignored(_) => {
                    ignored += 1;
                    assert!(cached.is_none());
                }
                other => panic!("unexpected event {other:?}"),
            }
            Ok(())
        })
        .unwrap();
        assert_eq!((files, ignored), (1, 1));
    }
    let file = temp.path().join("songs.json");
    scan.save(file.to_str().unwrap(), &state).unwrap();
    assert_eq!(read_cache(file.to_str().unwrap()).unwrap().songs.len(), 2);
    let mut visits = 0;
    scan.walk(root, &state, |_, _, _| {
        visits += 1;
        state.cancel();
        Ok(())
    })
    .unwrap();
    assert_eq!(visits, 1);
    let data = read_cache(file.to_str().unwrap()).unwrap();
    state.index_cache(data, || panic!("cancelled load consumed a random value"));
}

#[test]
fn folder_picker_updates_live_paths_without_duplicating_or_removing_stale_rows() {
    use performous::library::directory;
    use performous::settings::types::Control;
    let mut list = Control::default();
    let mut hidden = false;
    let path = b"native-\xff";
    let add = directory(Path::new(""), Path::new(""), false, false);
    add.choose(0, path, &mut list, &mut hidden);
    assert!(hidden);
    add.choose(1, path, &mut list, &mut hidden);
    add.choose(1, path, &mut list, &mut hidden);
    assert_eq!(list.text.len(), 1);
    assert!(list.contains(path));
    let remove = directory(Path::new(""), Path::new(""), true, true);
    remove.choose(0, path, &mut list, &mut hidden);
    assert!(!hidden);
    list.append(b"other");
    list.append(path);
    remove.choose(1, path, &mut list, &mut hidden);
    assert_eq!(list.text[0].bytes, b"other");
    assert_eq!(list.text[1].bytes, path);
    remove.choose(1, path, &mut list, &mut hidden);
    remove.choose(1, path, &mut list, &mut hidden);
    assert_eq!(list.text.len(), 1);
    assert!(!list.contains(path));
}

#[test]
fn songlist_follows_the_collator_and_preserves_the_file_on_invalid_order() {
    use performous::library::{export_ordered, types::ExportSong};
    let root = tempdir().unwrap();
    let folder = root.path().to_str().unwrap().as_bytes();
    let songs = [
        ExportSong {
            title: "second".into(),
            ..Default::default()
        },
        ExportSong {
            title: "first".into(),
            ..Default::default()
        },
    ];
    let errors = export_ordered(folder, &songs, &[1, 0]).unwrap();
    assert!(errors.is_empty());
    let path = root.path().join("songlist.xml");
    let xml = fs::read_to_string(&path).unwrap();
    assert!(xml.find("<title>first").unwrap() < xml.find("<title>second").unwrap());
    for order in [&[0, 3][..], &[0, 0], &[1]] {
        assert!(export_ordered(folder, &songs, order).is_err());
    }
    assert_eq!(fs::read_to_string(path).unwrap(), xml);
}
