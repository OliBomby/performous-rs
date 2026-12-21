//! Exercise the same interleaved capture and stereo output callbacks as the desktop.
use performous::{
    audio::{microphone, new_monitor},
    devices::types::{Mic, Routing},
    playback::{capture, inputs, output},
    settings::publish,
};

fn routing(playback: bool, mics: &[(usize, &str)]) -> Routing {
    Routing {
        playback,
        mics: mics
            .iter()
            .map(|&(channel, name)| Mic {
                channel,
                name: name.into(),
            })
            .collect(),
    }
}

fn wave(n: usize, hz: f32) -> f32 {
    0.25 * (n as f32 * hz * std::f32::consts::TAU / 48000.).sin()
}

#[test]
fn routes_follow_stream_order_and_ignore_unused_channels() {
    let mut mics = inputs();
    let mut first = capture(3);
    let mut second = capture(1);
    mics.connect(
        &mut first,
        9,
        48000.,
        &routing(true, &[(0, "red"), (2, "blue")]),
    )
    .unwrap();
    mics.connect(&mut second, 2, 11025., &routing(false, &[(0, "test")]))
        .unwrap();
    assert!(mics.playback());
    assert_eq!(mics.count(), 3);
    assert_eq!(mics.name(0), "red");
    assert_eq!(mics.name(1), "blue");
    assert_eq!(mics.name(2), "test");
    let opened = mics
        .routes()
        .iter()
        .map(|route| (route.index, route.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(opened, [(9, "OUT"), (9, "red"), (9, "blue"), (2, "test")]);
    let samples = (0..8192)
        .flat_map(|i| [wave(i, 110.), wave(i, 440.), wave(i, 220.)])
        .collect::<Vec<_>>();
    first.receive(&samples);
    for (i, hz) in [110., 220.].into_iter().enumerate() {
        let mic = mics.mic(i);
        mic.process();
        let reading = mic.reading(440.);
        assert!(reading.detected && (reading.frequency / hz - 1.).abs() < 0.05);
    }
    assert!(mics.mic(2).tones().is_empty());
}

#[test]
fn analyzer_reports_the_original_tones_and_vocal_range() {
    let mut mics = inputs();
    let mut stream = capture(1);
    mics.connect(&mut stream, 1, 48000., &routing(false, &[(0, "id")]))
        .unwrap();
    assert_eq!(mics.name(0), "id");
    assert!(!mics.playback());
    for hz in [
        0., 32.7, 36.7, 41.2, 43.7, 49., 55., 110., 220., 440., 880., 65.4, 73.4, 82.4, 1760.,
    ] {
        let mic = microphone(48000., 200).unwrap();
        let samples = (0..8192).map(|i| wave(i, hz)).collect::<Vec<_>>();
        mic.capture(&samples, 1, 0);
        mic.process();
        if hz == 0. {
            assert!(mic.tones().is_empty());
        } else if hz <= 880. {
            assert!(
                mic.tones()
                    .iter()
                    .any(|t| (t.freq / f64::from(hz) - 1.).abs() < 0.05),
                "{hz}"
            );
        }
        let reading = mic.reading(440.);
        if matches!(hz, 0. | 32.7 | 1760.) {
            assert!(!reading.detected, "{hz}");
        } else if matches!(hz, 65.4 | 73.4 | 82.4) {
            assert!(
                reading.detected && (reading.frequency / f64::from(hz) - 1.).abs() < 0.05,
                "{hz}"
            );
        }
    }
}

#[test]
fn monitor_starts_after_setup_and_preserves_every_sample_across_pause() {
    let mut mics = inputs();
    let mut stream = capture(3);
    mics.connect(
        &mut stream,
        0,
        48000.,
        &routing(true, &[(0, "red"), (2, "green")]),
    )
    .unwrap();
    let mut expected = [new_monitor(48000.), new_monitor(48000.)];
    let channels = [
        microphone(48000., 200).unwrap(),
        microphone(48000., 200).unwrap(),
    ];
    let samples = (0..2048)
        .flat_map(|i| [wave(i, 174.), 1., wave(i, 291.)])
        .collect::<Vec<_>>();
    stream.receive(&samples);
    for (i, mic) in channels.iter().enumerate() {
        mic.capture(&samples, 3, i * 2);
    }
    publish("audio/pass-through", 1.);
    let bus = output();
    let mut actual = [1.; 512];
    bus.render_block(&mut actual, 48000.);
    assert_eq!(actual, [0.; 512]);
    mics.activate(&bus);
    bus.pause(true);
    bus.render_block(&mut actual, 48000.);
    assert_eq!(actual, [0.; 512]);
    bus.pause(false);
    for _ in 0..6 {
        let mut block = [0.; 512];
        for (monitor, mic) in expected.iter_mut().zip(&channels) {
            monitor.mix_capture(mic, &mut block, 48000.);
        }
        bus.render_block(&mut actual, 48000.);
        assert!(block.iter().any(|&v| v != 0.));
        assert_eq!(actual.map(f32::to_bits), block.map(f32::to_bits));
    }
    publish("audio/pass-through", 0.);
    bus.render_block(&mut actual, 48000.);
    assert_eq!(actual, [0.; 512]);
}

#[test]
fn invalid_capture_assignment_leaves_the_device_free() {
    let mut mics = inputs();
    let mut stream = capture(1);
    assert!(
        mics.connect(
            &mut stream,
            1,
            48000.,
            &routing(true, &[(0, "red"), (1, "blue")])
        )
        .is_err()
    );
    assert!(mics.routes().is_empty());
    assert_eq!(mics.count(), 0);
    assert!(!mics.playback());
    mics.connect(&mut stream, 1, 48000., &routing(true, &[(0, "red")]))
        .unwrap();
    assert_eq!(mics.count(), 1);
}

#[test]
fn ring_peeks_do_not_consume_and_overflow_keeps_the_latest_complete_window() {
    use performous::audio::new_samples;
    let input = new_samples(16);
    assert_eq!(input.available(), 0);
    input.insert(&[1., 2.]);
    assert_eq!(input.available(), 2);
    input.pop(2);
    input.insert(&[1., 2., 3.]);
    let mut out = [0.; 2];
    assert!(input.read(&mut out));
    assert_eq!(out, [1., 2.]);
    assert!(input.read(&mut []));
    assert!(!input.read(&mut [0.; 4]));
    assert_eq!(input.available(), 3);
    input.insert(&[1., 2., 3.]);
    assert_eq!(input.available(), 6);
    let samples = [1., 2., 3., 4., 5., 6.];
    for chunks in [4, 6, 3] {
        let input = new_samples(4);
        for chunk in samples.chunks(chunks) {
            input.insert(chunk);
        }
        let mut out = [0.; 4];
        assert!(input.read(&mut out));
        assert_eq!(out, [3., 4., 5., 6.]);
        assert_eq!(input.available(), 4);
    }
}
