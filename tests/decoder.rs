use performous::playback::{
    GainSource, TimestampMode, gain, seek_timestamp, timeline, timestamp_mode,
};

#[test]
fn r128_precedes_replaygain_except_for_zero_and_non_normal_tags() {
    let bytes = (-325_000i32).to_ne_bytes();
    let normalized = gain(-256., &bytes);
    assert_eq!(normalized.source, GainSource::R128);
    assert_eq!(normalized.db, 4.);
    assert_eq!(normalized.factor, 10.0_f64.powf(0.2));
    for tag in [0., f64::NAN, f64::INFINITY, f64::from_bits(1)] {
        let fallback = gain(tag, &bytes);
        assert_eq!(fallback.source, GainSource::Replay);
        assert_eq!(fallback.db, -3.25);
        assert_eq!(fallback.factor, 10.0_f64.powf(-3.25 / 20.));
    }
    assert_eq!(gain(0., &bytes[..3]).source, GainSource::NoneFound);
    assert_eq!(gain(0., &[]).factor, 1.);
    assert_eq!(
        gain(0., &i32::MIN.to_ne_bytes()).source,
        GainSource::NoneFound
    );
    assert_eq!(gain(0., &0i32.to_ne_bytes()).source, GainSource::Replay);
    assert_eq!(gain(-1280., &[]).db, 0.);
    assert_eq!(gain(f64::MAX, &[]).factor, 1.);
    assert_eq!(gain(0., &i32::MAX.to_ne_bytes()).factor, 1.);
}

#[test]
fn timestamps_follow_packet_pts_and_count_output_frames_after_resampling() {
    let mut time = timeline();
    let base = 1. / 44100.;
    time.timestamp(51_100, 7000, base);
    let at = 51_100. * base - 7000. * base;
    assert_eq!(time.position, at);
    assert_eq!(time.audio_block(48000, 441, 480, base), Ok(96000));
    assert_eq!(time.position, at + 441. * base);
    time.timestamp(i64::MIN, 0, base);
    assert_eq!(time.position, at + 441. * base);
    time.timestamp(0, i64::MIN, base);
    assert_eq!(time.audio_block(48000, 441, 480, base), Ok(96960));
    time.after_seek(timestamp_mode("mpegts", false, true));
    assert!(time.accept_packet(false));
    time.timestamp(0, 4410, base);
    assert_eq!(time.audio_block(48000, 441, 480, base), Ok(-9598));
    time.after_seek(timestamp_mode("mpegts", true, true));
    assert!(!time.accept_packet(false));
    assert!(time.accept_packet(true));
    assert!(time.accept_packet(false));
    time.after_seek(timestamp_mode("matroska", true, true));
    assert!(time.accept_packet(false));
}

#[test]
fn reject_invalid_audio_and_seek_timestamps_before_integer_conversion() {
    assert_eq!(seek_timestamp(-1.0000009), Ok(-1_000_000));
    let mut time = timeline();
    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX] {
        assert!(seek_timestamp(invalid).is_err());
        time.position = invalid;
        assert!(time.audio_block(48000, 128, 128, 0.5).is_err());
    }
    time.frames = i64::MAX / 2 - 64;
    assert!(time.audio_block(48000, 128, 128, 0.5).is_err());
    assert!(time.audio_block(48000, 128, -1, 0.5).is_err());
    assert!(!time.failed(false));
    assert!(!time.failed(false));
    assert!(time.failed(false));
    assert!(!time.failed(false));
    assert!(time.failed(true));
}

#[test]
fn avi_slots_preserve_gaps_explicit_pts_and_seek_boundaries() {
    let mut time = timeline();
    for tick in [20, 22, 23, 24] {
        time.avi_packet(tick);
    }
    for (pts, expected) in [(i64::MIN, 0.), (i64::MIN, 2.), (25, 5.)] {
        time.timestamp(pts, 20, 1.);
        assert_eq!(time.position, expected);
    }
    time.after_seek(timestamp_mode("avi", true, true));
    time.avi_packet(200);
    time.timestamp(i64::MIN, 20, 1.);
    assert_eq!(time.position, 180.);
}

#[test]
fn avi_packet_slots_only_apply_to_h264_video() {
    assert_eq!(timestamp_mode("avi", true, true), TimestampMode::AviH264);
    assert_eq!(timestamp_mode("avi", true, false), TimestampMode::Normal);
    assert_eq!(timestamp_mode("avi", false, true), TimestampMode::Normal);
    assert_eq!(
        timestamp_mode("matroska", true, true),
        TimestampMode::Normal
    );
    assert_eq!(
        timestamp_mode("mpegts", false, false),
        TimestampMode::Normal
    );
    assert_eq!(
        timestamp_mode("mpegts", true, false),
        TimestampMode::Transport
    );
}

#[test]
fn track_peak_limits_boosts_without_changing_quieter_playback() {
    let replay = |db: i32, peak: u32| [(db * 100_000).to_ne_bytes(), peak.to_ne_bytes()].concat();
    let hot = replay(8, 80_000);
    for tag in [0., 256.] {
        let limited = gain(tag, &hot);
        assert!((limited.factor - 1.25).abs() < 1e-6);
        assert!((limited.db - 1.9382).abs() < 1e-4);
    }
    assert_eq!(gain(0., &replay(-3, 80_000)).db, -3.);
    assert_eq!(gain(0., &replay(8, 0)).db, 8.);
    assert_eq!(gain(0., &replay(0, 125_000)).factor, 0.8);
}
