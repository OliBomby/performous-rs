use super::*;
use crate::{
    library::empty_chart,
    playback::{AudioReader, MIX_RATE},
};
use std::{
    fs,
    time::{Duration, Instant},
};

fn song(path: &Path) -> Song {
    let mut chart = empty_chart(0);
    chart
        .music
        .set_track("background", path.as_os_str().as_encoded_bytes());
    Song::new(chart)
}

#[test]
fn priorities_follow_queue_and_view_changes_before_the_rest_of_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let paths = ["first", "next", "selected", "new", "ordinary", "loose"]
        .map(|name| root.join(format!("{name}.wav")));
    for file in &paths {
        fs::write(file, []).unwrap();
    }
    let outside = tempfile::NamedTempFile::with_suffix(".wav").unwrap();
    let songs = paths.iter().map(|p| song(p)).collect::<Vec<_>>();
    let queue = Queue::default();
    queue.push(songs[0].clone());
    let selected = Mutex::new(Some(songs[2].clone()));
    let pass = Pass {
        roots: vec![root],
        songs: Arc::new(vec![
            Live {
                id: 0,
                song: song(outside.path()),
            },
            Live {
                id: 1,
                song: songs[4].clone(),
            },
            Live {
                id: 2,
                song: songs[0].clone(),
            },
        ]),
        stop: Arc::default(),
    };
    let mut seen = Vec::new();
    pass.for_each(&queue, &selected, |group| {
        seen.extend_from_slice(group);
        if seen.len() == 1 {
            queue.push(songs[1].clone());
        }
        if seen.len() == 3 {
            *selected.lock().unwrap() = Some(songs[3].clone());
        }
    });
    assert_eq!(seen, paths);
}

#[test]
fn queued_and_selected_alternates_get_independent_gain_before_library_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let [queued, selected, ordinary] = ["queued", "selected", "ordinary"].map(|folder| {
        let path = root.join(folder);
        fs::create_dir(&path).unwrap();
        let file = path.join("main.wav");
        tone(&file, 0.1, 4);
        file
    });
    let off = queued.with_file_name("off-vocal.WAV");
    let other = selected.with_file_name("alternate.wav");
    let short = queued.with_file_name("short.wav");
    let preview = queued.with_file_name("preview.wav");
    let stem = queued.with_file_name("drums.wav");
    tone(&off, 0.4, 6);
    tone(&other, 0.3, 4);
    tone(&short, 0.2, 1);
    tone(&preview, 0.2, 4);
    tone(&stem, 0.2, 4);
    let queue = Queue::default();
    queue.push(song(&queued));
    let pass = Pass {
        roots: vec![root],
        songs: Arc::new(vec![Live {
            id: 3,
            song: song(&ordinary),
        }]),
        stop: Arc::default(),
    };
    let mut groups = Vec::new();
    pass.for_each(&queue, &Mutex::new(Some(song(&selected))), |files| {
        groups.push(files.to_vec());
    });
    assert_eq!(
        groups[..5],
        [queued, off, selected, other, ordinary].map(|p| vec![p])
    );
    assert_eq!(groups.len(), 8);
}

#[test]
fn ordinary_charts_keep_their_stems_even_when_another_backing_has_the_same_length() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let [first, second, stem, loose] =
        ["first.wav", "second.wav", "drums.wav", "alternate.wav"].map(|name| root.join(name));
    for file in [&first, &second, &stem, &loose] {
        tone(file, 0.1, 1);
    }
    let mut band = song(&second);
    band.edit()
        .music
        .set_track("drums", stem.as_os_str().as_encoded_bytes());
    let pass = Pass {
        roots: vec![root],
        songs: Arc::new(vec![
            Live {
                id: 4,
                song: song(&first),
            },
            Live { id: 5, song: band },
        ]),
        stop: Arc::default(),
    };
    let mut groups = Vec::new();
    pass.for_each(&Queue::default(), &Mutex::default(), |files| {
        groups.push(files.to_vec())
    });
    assert_eq!(groups, [vec![first], vec![second, stem], vec![loose]]);
}

#[test]
fn full_mix_is_measured_separately_from_an_instrumental_and_vocals() {
    let mut music = Music::default();
    music.set_track("background", b"full.wav");
    music.set_track("Instrumental", b"instrumental.wav");
    music.set_track("Vocals", b"vocals.wav");
    music.set_track("Guitar", b"");
    for priority in [false, true] {
        let mut groups = Vec::new();
        let backing = process_stems(
            &music,
            priority,
            |path| Some(path.to_owned()),
            |paths| {
                groups.push(paths.to_vec());
            },
        );
        assert_eq!(
            groups,
            [
                vec![PathBuf::from("full.wav")],
                vec![
                    PathBuf::from("instrumental.wav"),
                    PathBuf::from("vocals.wav")
                ],
            ]
        );
        assert_eq!(
            backing.as_deref(),
            priority.then_some(Path::new("full.wav"))
        );
    }
}

#[test]
fn chart_stems_stay_together_and_are_not_repeated_by_the_directory_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let [backing, vocals, loose] =
        ["music.wav", "vocals.wav", "loose.wav"].map(|name| root.join(name));
    for path in [&backing, &vocals, &loose] {
        fs::write(path, []).unwrap();
    }
    let mut chart = empty_chart(0);
    for (name, path) in [
        ("background", &backing),
        ("vocals", &vocals),
        ("duplicate", &backing),
    ] {
        chart
            .music
            .set_track(name, path.as_os_str().as_encoded_bytes());
    }
    #[cfg(unix)]
    let outside = tempfile::NamedTempFile::with_suffix(".wav").unwrap();
    #[cfg(unix)]
    {
        let link = root.join("outside.wav");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        chart
            .music
            .set_track("external", link.as_os_str().as_encoded_bytes());
    }
    let pass = Pass {
        roots: vec![root.clone(), root],
        songs: Arc::new(vec![Live {
            id: 6,
            song: Song::new(chart),
        }]),
        stop: Arc::default(),
    };
    let mut groups = Vec::new();
    pass.for_each(&Queue::default(), &Mutex::default(), |paths| {
        groups.push(paths.to_vec())
    });
    assert_eq!(groups, [vec![backing, vocals], vec![loose]]);
}

fn open(path: &Path) -> AudioReader {
    AudioReader::open(path.as_os_str().as_encoded_bytes(), 192_000, MIX_RATE).unwrap()
}

fn peak(reader: &AudioReader) -> f32 {
    let mut pcm = [0.; 960];
    let start = Instant::now();
    while !reader.samples().prepare(0) {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    assert!(reader.samples().read(&mut pcm, 0, 1.));
    pcm.into_iter().map(f32::abs).fold(0., f32::max)
}

#[test]
fn off_vocal_inherits_the_untagged_originals_measurement_and_cached_mix_gain() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let paths = ["song.aac", "other.aac"].map(|name| root.join(name));
    for path in &paths {
        fs::copy("tests/replays/channel-change.aac", path).unwrap();
    }
    let stop = DecoderStop::default();
    let expected = |(db, peak): (f64, f64)| {
        vec![
            ("REPLAYGAIN_TRACK_GAIN", format!("{db:+.2} dB")),
            ("REPLAYGAIN_TRACK_PEAK", format!("{peak:.8}")),
        ]
    };
    let original = reader::measure(std::iter::once(paths[0].as_path()), &stop).unwrap();
    assert_eq!(
        off_vocal_tags(&paths[0], &stop).unwrap(),
        expected(original)
    );
    let cache = cache::shared();
    assert!(tags::process(&paths, &stop, cache, || false));
    let mix = cache.matching(&paths).unwrap();
    assert_ne!(mix.peak, original.1);
    assert_eq!(
        off_vocal_tags(&paths[0], &stop).unwrap(),
        expected((mix.db, mix.peak))
    );
}

#[test]
fn tagging_preserves_the_open_reader_and_normalizes_the_next_play() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("song.wav");
    // Six seconds crosses the 1 MiB copy boundary and leaves a partial chunk.
    tone(&file, 0.05, 6);
    let original = fs::read(&file).unwrap();
    let playing = open(&file);
    assert_eq!(fs::read(&file).unwrap(), original);
    let stop = DecoderStop::default();
    tags::process(std::slice::from_ref(&file), &stop, cache::shared(), || true);
    let tagged = fs::read(&file).unwrap();
    assert_ne!(tagged.len(), original.len());
    assert_eq!(&tagged[44..original.len()], &original[44..]);
    assert!((peak(&playing) - 0.05).abs() < 0.001);
    assert!((peak(&open(&file)) - 0.126).abs() < 0.003);
    tags::process(std::slice::from_ref(&file), &stop, cache::shared(), || true);
    assert_eq!(fs::read(&file).unwrap(), tagged);
}

#[test]
fn measured_peak_prevents_clipping_and_stems_share_one_gain() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let file = root.join("transient.wav");
    tone(&file, 0.05, 1);
    let mut bytes = fs::read(&file).unwrap();
    let at = bytes.len() - 48;
    bytes[at..at + 2].copy_from_slice(&16384i16.to_le_bytes());
    fs::write(&file, bytes).unwrap();
    let stop = DecoderStop::default();
    tags::process(std::slice::from_ref(&file), &stop, cache::shared(), || {
        false
    });
    assert!((peak(&open(&file)) - 0.1).abs() < 0.001);

    let stems = ["vocals.wav", "music.wav"].map(|name| root.join(name));
    tone(&stems[0], 0.1, 1);
    tone(&stems[1], 0.4, 1);
    tags::process(&stems, &stop, cache::shared(), || false);
    let [vocals, music] = stems.map(|p| peak(&open(&p)));
    assert!((music / vocals - 4.).abs() < 0.01);
    assert!((vocals + music - 0.126).abs() < 0.003);
}

#[test]
fn background_worker_caches_unindexed_files_and_leaves_sources_alone() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let file = root.join("song.wav");
    let broken = root.join("broken.ogg");
    fs::write(&broken, b"not an audio stream").unwrap();
    tone(&file, 0.8, 1);
    let original = fs::read(&file).unwrap();
    let progress = Progress::default();
    progress.song_roots().push(root);
    assert!(progress.start());
    let mut tagger = Tagger::start(Arc::default()).unwrap();
    tagger.update(&progress, None, false);
    assert!(tagger.stop.is_none());
    progress.finish();
    tagger.update(&progress, None, true);
    let start = Instant::now();
    while cache::shared().factor(&file).is_none() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "worker did not measure WAV"
        );
        thread::sleep(Duration::from_millis(10));
    }
    drop(tagger);
    assert_eq!(fs::read(&file).unwrap(), original);
    assert!((peak(&open(&file)) - 0.126).abs() < 0.003);
    assert_eq!(fs::read(&broken).unwrap(), b"not an audio stream");
}

#[test]
fn cached_mix_survives_reload_and_invalidates_together() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    #[cfg(unix)]
    let vocals = library::native_path(b"vocals-\xff.wav").unwrap();
    #[cfg(not(unix))]
    let vocals = "vocals.wav";
    let stems = [root.join("music.wav"), root.join(vocals)];
    for path in &stems {
        tone(path, 0.2, 1);
    }
    let file = root.join("loudness.json");
    fs::write(&file, "{corrupt").unwrap();
    let cache = cache::Cache::load(&file);
    let stop = DecoderStop::default();
    assert!(tags::process(&stems, &stop, &cache, || false));
    cache.save();
    let loaded = cache::Cache::load(&file);
    assert!(!tags::process(&stems, &stop, &loaded, || false));
    assert!(loaded.matching(&stems[..1]).is_none());
    let factor = loaded.factor(&stems[0]).unwrap();
    assert!((0.4 * factor - 0.126).abs() < 0.003);
    assert_eq!(loaded.factor(&stems[1]), Some(factor));

    let timestamp = fs::metadata(&stems[1]).unwrap().modified().unwrap();
    let set_time = |time| {
        fs::File::options()
            .write(true)
            .open(&stems[1])
            .unwrap()
            .set_modified(time)
            .unwrap()
    };
    set_time(timestamp - Duration::from_secs(10));
    assert!(loaded.factor(&stems[0]).is_none());
    tone(&stems[1], 0.3, 2);
    set_time(timestamp);
    assert!(loaded.factor(&stems[0]).is_none());
    assert!(tags::process(&stems, &stop, &loaded, || false));
    assert_ne!(loaded.factor(&stems[0]), Some(factor));
}

#[test]
fn cached_read_only_audio_is_taggable_after_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let paths = [root.join("music.wav")];
    let path = &paths[0];
    tone(path, 0.05, 1);
    let original = fs::read(path).unwrap();
    let permissions = fs::metadata(path).unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(path, readonly).unwrap();
    let stop = DecoderStop::default();
    let cache = cache::shared();
    assert!(tags::process(&paths, &stop, cache, || false));
    assert!((peak(&open(path)) - 0.126).abs() < 0.003);
    assert_eq!(fs::read(path).unwrap(), original);
    fs::set_permissions(path, permissions).unwrap();
    tags::process(&paths, &stop, cache, || true);
    assert_ne!(fs::read(path).unwrap(), original);
    assert!(crate::playback::reader::has_gain(path.as_os_str().as_encoded_bytes(), &stop).unwrap());
    assert!((peak(&open(path)) - 0.126).abs() < 0.003);
}

#[test]
fn partial_tag_export_keeps_the_mix_gain_for_read_only_stems() {
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let stems = ["music.wav", "vocals.wav", "missing.wav"].map(|name| root.join(name));
    tone(&stems[0], 0.4, 1);
    tone(&stems[1], 0.1, 1);
    let permissions = fs::metadata(&stems[1]).unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&stems[1], readonly).unwrap();
    let cache = cache::shared();
    let stop = DecoderStop::default();
    assert!(tags::process(&stems, &stop, cache, || true));
    fs::set_permissions(&stems[1], permissions).unwrap();
    assert!(cache.factor(&stems[0]).is_none());
    assert!(cache.factor(&stems[1]).is_some());
    assert!(!tags::process(&stems, &stop, cache, || false));
    let vocals = peak(&open(&stems[1]));
    let music = peak(&open(&stems[0]));
    assert!((music / vocals - 4.).abs() < 0.01);
    assert!((vocals + music - 0.126).abs() < 0.003);
}

// Stereo 1 kHz at 48 kHz. A full-scale sine on both channels is about 0 LUFS.
fn tone(path: &Path, amplitude: f32, seconds: u32) {
    let len = 48_000 * seconds * 4;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + len).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend(48_000u32.to_le_bytes());
    wav.extend(192_000u32.to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend(len.to_le_bytes());
    for i in 0..len / 4 {
        let phase = (i % 48) as f32 * std::f32::consts::TAU / 48.;
        let value = (amplitude * 32767. * phase.sin()) as i16;
        wav.extend(value.to_le_bytes());
        wav.extend(value.to_le_bytes());
    }
    fs::write(path, wav).unwrap();
}
