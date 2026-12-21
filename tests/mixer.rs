use performous::playback::{effect, mixer, stream, transport, types::Preparation};

#[test]
fn live_tracks_share_decoder_writes_and_apply_gain_before_the_fade() {
    let mut time = transport(8, false, false);
    let mut mix = mixer(8, 0.5);
    let mut first = stream(64, 8);
    let mut second = stream(64, 8);
    first.configure(0.5, 0.5);
    second.configure(2.0, 1.0);
    mix.attach(&mut time, "guitar".into(), &first);
    mix.attach(&mut time, "vocals".into(), &second);
    mix.track_level("guitar", 0.25);
    mix.pitch_bend("vocals", -0.5);
    mix.track_level("missing", 0.0);
    assert_eq!(time.duration(), 2.0);
    assert_eq!(time.prepare_track(&first, "guitar"), Preparation::Waiting);
    first.write(&[32767; 16], 0);
    second.write(&[-32767; 16], 0);
    assert_eq!(time.prepare_track(&first, "guitar"), Preparation::Ready);
    let mut frame = [0.25; 4];
    assert!(mix.render(&time, &mut frame, 50));
    assert_eq!(frame, [0.140625, 0.140625, 0.03125, 0.03125]);
    // The first track ends at sample 8. The other track keeps playing.
    frame.fill(0.0);
    assert!(mix.render(&time, &mut frame, 100));
    assert_eq!(frame, [-0.75, -0.75, -1.0, -1.0]);
    time.skip(10.0);
    assert!(!mix.render(&time, &mut frame, 100));
}

#[test]
fn crossfade_changes_both_streams_per_stereo_frame() {
    let mut old = mixer(4, 0.0);
    let mut new = mixer(4, 1.0);
    let mut a = transport(4, false, false);
    let mut b = transport(4, true, true);
    let left = stream(64, 4);
    let right = stream(64, 4);
    left.write(&[32767, 0].repeat(12), 0);
    right.write(&[0, 32767].repeat(12), 0);
    old.attach(&mut a, "left".into(), &left);
    new.attach(&mut b, "right".into(), &right);
    assert!(old.render(&a, &mut [0.0; 2], 100));
    old.crossfade(&new);
    let mut frame = [0.0; 8];
    assert!(new.render(&b, &mut frame, 100));
    assert!(!old.render(&a, &mut frame, 100));
    assert_eq!(frame, [0.75, 0.25, 0.5, 0.5, 0.25, 0.75, 0.0, 1.0]);
}

#[test]
fn preview_analysis_and_center_suppression_depend_on_preview_mode() {
    let time = transport(4, true, false);
    let decoder = stream(64, 4);
    decoder.write(&[32767; 12], 0);
    assert_eq!(
        time.prepare_track(&decoder, "background"),
        Preparation::Ready
    );
    time.seek(0.25);
    time.seek(f64::INFINITY);
    assert_eq!(
        time.prepare_track(&decoder, "background"),
        Preparation::Analyze
    );
    assert_eq!(time.prepare_track(&decoder, "MAIN"), Preparation::Ready);

    let mut time = transport(4, false, false);
    let mut mix = mixer(4, 0.0);
    mix.attach(&mut time, "background".into(), &decoder);
    time.seek(0.25);
    time.toggle_center();
    let mut frame = [0.0, 0.25];
    assert!(mix.render(&time, &mut frame, 100));
    assert_eq!(frame, [-0.25; 2]);
}

#[test]
fn effects_start_silent_and_stop_at_eof() {
    let mut source = stream(64, 4);
    source.configure(0.5, 1.0);
    source.write(&[32767; 8], 0);
    let mut hit = effect();
    let mut output = [0.125; 2];
    hit.render_effect(&source, &mut output, 100);
    assert_eq!(output, [0.125; 2]);
    hit.trigger();
    hit.render_effect(&source, &mut output, 50);
    assert_eq!(output, [0.625; 2]);
    hit.render_effect(&source, &mut output, 50);
    hit.render_effect(&source, &mut output, 50);
    assert_eq!(output, [0.625; 2]);
}

#[test]
fn a_mid_song_format_change_can_extend_an_underestimated_track() {
    use performous::playback::{mixer, stream, transport};

    for changed in [false, true] {
        let mut clock = transport(4, false, false);
        let mut mix = mixer(4, 0.1);
        let mut source = stream(32, 4);
        source.configure(1.0, 1.0);
        mix.attach(&mut clock, "background".into(), &source);
        source.write(&[1000; 6], 0);
        if changed {
            source.format_changed();
        }
        source.write(&[2000; 10], 6);
        assert_eq!(clock.duration(), if changed { 2.0 } else { 1.0 });
        let mut data = [0.0; 4];
        assert!(source.read(&mut data, 0, 1.0));
        assert_eq!(source.read(&mut data, 4, 1.0), changed);
        assert_eq!(source.read(&mut data, 8, 1.0), changed);
        assert!(!source.read(&mut data, 12, 1.0));
    }
}
