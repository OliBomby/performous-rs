use performous::{
    playback::{
        Output, Ticket, mixer, output, stream, transport,
        types::{Guide, Preparation},
    },
    settings::publish,
};

fn queue(bus: &Output, frame: [i16; 2], fade: f64) -> Ticket {
    publish("audio/music_volume", 100.);
    let mut time = transport(4, false, false);
    let mut mix = mixer(4, fade);
    let mut track = stream(128, 4);
    track.configure(6., 1.);
    mix.attach(&mut time, "guitar".into(), &track);
    let ticket = bus.enqueue(time, mix);
    assert_eq!(ticket.prepare(&track, "guitar"), Preparation::Waiting);
    track.write(&frame.repeat(24), 0);
    assert_eq!(ticket.prepare(&track, "guitar"), Preparation::Ready);
    ticket
}

#[test]
fn replacing_a_preload_cancels_the_old_song_and_queued_commands() {
    let bus = output();
    assert!(!bus.playing());
    assert!(bus.ended());
    let first = queue(&bus, [32767, 0], 0.);
    assert!(bus.playing());
    assert!(!bus.ended());
    assert!(bus.duration().is_nan());
    bus.track_level("guitar".into(), 0.);
    let second = queue(&bus, [0, 32767], 0.);
    assert!(first.expired() && !second.expired());
    assert!(!bus.update(false));
    assert!(bus.position().is_nan());
    assert!(bus.update(true));
    assert_eq!(bus.duration(), 6.);
    assert!(!bus.update(true));
    let mut frame = [7.; 2];
    assert!(bus.music(&mut frame));
    assert_eq!(frame, [0., 1.]);
    bus.pause(true);
    assert!(!bus.music(&mut frame));
    assert_eq!(frame, [0., 0.]);
    bus.seek_to(0.25);
    assert!(!bus.paused());
    bus.track_level("guitar".into(), 0.125);
    bus.pitch_bend("guitar".into(), -0.5);
    bus.update(false);
    assert!(bus.music(&mut frame));
    assert_eq!(frame, [0., 0.125]);
}

#[test]
fn absolute_seek_while_preloading_survives_the_handoff() {
    let bus = output();
    queue(&bus, [32767, 0], 0.);
    bus.pause(true);
    assert!(!bus.update(false));
    bus.seek_to(2.);
    bus.skip_by(1.); // A relative skip cannot move a song without a clock.
    assert!(bus.update(true));
    assert!(bus.music(&mut [0.; 2]));
    assert!((2.0..=2.25).contains(&bus.position()));
}

#[test]
fn crossfading_retires_both_mixers_until_the_next_load() {
    let bus = output();
    let left = queue(&bus, [32767, 0], 0.);
    assert!(bus.update(true));
    bus.music(&mut [0.; 2]);
    let right = queue(&bus, [0, 32767], 1.);
    assert!(bus.duration().is_nan());
    assert!(bus.update(true));
    let mut frame = [0.; 8];
    bus.music(&mut frame);
    assert_eq!(frame, [0.75, 0.25, 0.5, 0.5, 0.25, 0.75, 0., 1.]);
    bus.fade_out(4., 1.);
    bus.update(false);
    bus.music(&mut frame);
    assert_eq!(frame, [0., 0.75, 0., 0.5, 0., 0.25, 0., 0.]);
    assert!(!bus.playing());
    assert!(!left.expired() && !right.expired());
    let stop = bus.enqueue(transport(4, false, false), mixer(4, 0.));
    assert!(left.expired() && right.expired());
    assert!(!stop.expired());
    assert!(bus.update(true));
    assert!(bus.music(&mut frame));
    assert_eq!(frame, [0.; 8]);
    assert!(!bus.playing());
}

#[test]
fn samples_restart_after_pause_and_synth_follows_the_effects() {
    publish("audio/fail_volume", 50.);
    let bus = output();
    queue(&bus, [0, 0], 0.);
    let hit = stream(64, 4);
    hit.write(&[32767, -32767, 0, 0, 0, 0], 0);
    bus.add_sample("kick".into(), &hit, vec!["kick".into()]);
    bus.trigger("kick".into());
    bus.pause(true);
    assert!(bus.update(true));
    let mut frame = [1.; 2];
    assert!(!bus.music(&mut frame));
    bus.pause(false);
    assert!(bus.music(&mut frame));
    bus.finish_block(&mut frame);
    assert_eq!(frame, [0.5, -0.5]);
    bus.toggle_synth(
        vec![Guide {
            begin: 0.,
            end: 10.,
            note: 0.,
            sleep: true,
        }],
        4.,
    );
    bus.trigger("kick".into());
    bus.update(false);
    bus.music(&mut frame);
    bus.finish_block(&mut frame);
    // A restart first requests a decoder seek, silencing this block.
    assert_eq!(frame, [0., 0.]);
    let request = hit.request(false);
    assert_eq!(request.action, performous::playback::types::Action::Seek);
    assert_eq!(request.seconds, 0.25);
    hit.write(&[32767, -32767], 2);
    bus.music(&mut frame);
    bus.finish_block(&mut frame);
    assert_eq!(frame, [0.15, -0.15]);
    bus.trigger("kick".into());
    bus.remove_sample("kick");
    bus.update(false);
    bus.stop_synth();
    bus.music(&mut frame);
    bus.finish_block(&mut frame);
    assert_eq!(frame, [0.; 2]);
}

#[test]
fn rendering_and_seeking_during_repeated_preloads_do_not_share_mutable_buffers() {
    let bus = output();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..2000 {
                bus.update(true);
                let mut frame = [0.; 8];
                if bus.music(&mut frame) {
                    bus.finish_block(&mut frame);
                }
                assert!(frame.iter().all(|s| s.is_finite()));
            }
        });
        scope.spawn(|| {
            for n in 0..500 {
                bus.pause(n % 3 == 0);
                if n % 2 == 0 {
                    bus.skip_by(0.);
                } else {
                    bus.seek_to(0.);
                }
                bus.toggle_center();
                bus.track_level("guitar".into(), 0.75);
                bus.trigger("missing".into());
                let _ = (bus.position(), bus.duration(), bus.playing());
            }
        });
        for _ in 0..100 {
            let time = transport(4, false, false);
            bus.enqueue(time, mixer(4, 0.5));
        }
    });
}

#[test]
fn mixed_instrument_commands_reach_the_active_song() {
    use performous::{guitar::cached_band, library::empty_chart, sing::stage};
    let bus = output();
    let _song = queue(&bus, [32767, 0], 0.);
    assert!(bus.update(true));
    let mut chart = empty_chart(0);
    chart.band = cached_band(false, false, true);
    chart.music.set_track("guitar", b"guitar.ogg");
    chart.music.set_track("background", b"song.ogg");
    let mut scene = stage();
    scene.instrument("Gitarre", 0.125, 0.5);
    scene.instrument("Gitarre", 0.375, -0.5);
    scene.translate_stem("guitar", "Gitarre".into());
    scene.translate_stem("background", "Begleitung".into());
    bus.mix_stage(&mut scene, &mut chart, false);
    // The queued command outlives the stage's cache.
    scene.reset();
    bus.update(false);
    let mut frame = [0.; 2];
    assert!(bus.music(&mut frame));
    assert_eq!(frame, [0.25, 0.]);
}

#[test]
fn only_home_and_backwards_seeks_rewind_the_lyric_layout() {
    use performous::{library::empty_chart, sing::types::Shortcut};
    let bus = output();
    let song = empty_chart(0);
    for (key, reset, paused) in [
        (Shortcut::Forward, false, false),
        (Shortcut::Backward, true, false),
        (Shortcut::Home, true, false),
        (Shortcut::Ignore, false, true),
    ] {
        bus.pause(true);
        assert_eq!(bus.playback_shortcut(&song, key, 48000.), reset);
        assert_eq!(bus.paused(), paused);
    }
}
