use performous::{
    playback::{output, types::SongFiles},
    settings::publish,
};
use std::{
    fs, thread,
    time::{Duration, Instant},
};

fn play(files: &SongFiles, preview: bool) -> f32 {
    let out = output();
    out.play_files(files, preview, false, 0., 0.).unwrap();
    let start = Instant::now();
    let mut pcm = [0.; 960];
    loop {
        out.begin_block(&mut pcm);
        let peak = pcm.iter().copied().map(f32::abs).fold(0., f32::max);
        if peak > 0. {
            return peak;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "no audio after preload"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn untagged_music_plays_at_original_level_without_waiting_for_a_scan() {
    publish("audio/music_volume", 100.);
    publish("audio/preview_volume", 100.);
    publish("audio/normalize_songs", 1.);
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("song.aac");
    fs::copy("tests/replays/channel-change.aac", &file).unwrap();
    let mut files = SongFiles::default();
    files.set_track("background", file.as_os_str().as_encoded_bytes());
    let original = fs::read(&file).unwrap();
    let baseline = play(&files, true);
    assert_eq!(play(&files, false), baseline);
    assert_eq!(fs::read(&file).unwrap(), original);

    use lofty::tag::{ItemKey, Tag, TagExt, TagType};
    let mut tag = Tag::new(TagType::Id3v2);
    assert!(tag.insert_text(ItemKey::ReplayGainTrackGain, "-6.02 dB".into()));
    tag.save_to_path(&file, Default::default()).unwrap();
    assert!((play(&files, false) / baseline - 0.5).abs() < 0.001);
    publish("audio/normalize_songs", 0.);
    assert_eq!(play(&files, false), baseline);
}
