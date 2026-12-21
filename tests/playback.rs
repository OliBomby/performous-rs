use performous_core::playback::{
    self,
    ffi::{Action, Guide},
};

#[test]
fn short_reads_gain_wrap_and_seek() {
    let mut buffer = playback::stream(8, 4);
    buffer.configure(10.0, 0.5);
    assert!(!buffer.prepare(0));
    buffer.write(&[32767, -32767, 16384, -16384, 100, 200], 0);
    assert!(buffer.prepare(0));
    let mut out = [1.0; 4];
    assert!(buffer.read(&mut out, 0, 0.5));
    assert_eq!(
        out,
        [1.25, 0.75, 1.0 + 4096.0 / 32767.0, 1.0 - 4096.0 / 32767.0]
    );
    assert_eq!(buffer.write(&[300, 400, 500, 600], 6), 6);
    let mut wrapped = [0.0; 6];
    assert!(buffer.read(&mut wrapped, 4, 1.0));
    assert_eq!(
        wrapped,
        [50., 100., 150., 200., 250., 300.].map(|s| s / 32767.0)
    );
    assert!(buffer.read(&mut out, 2, 1.0));
    assert_eq!(out, [0.0; 4]);
    let request = buffer.request(false);
    assert_eq!(request.action, Action::Seek);
    assert_eq!(request.seconds, 0.75);
    assert!(!buffer.read(&mut out, 76, 1.0));
}

#[test]
fn oversized_decoder_frames_wrap_without_overwriting_other_memory() {
    let buffer = playback::stream(4, 4);
    buffer.write(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 0);
    let mut out = [0.0; 2];
    buffer.preview(&mut out, 0.5);
    assert_eq!(
        out,
        [
            9.0 / 32767.0 + 10.0 / 32767.0,
            11.0 / 32767.0 + 12.0 / 32767.0
        ]
    );
    assert!(!buffer.read(&mut out, i64::MAX, 1.0));
    assert!(buffer.read(&mut out, i64::MIN, 1.0));
    assert_eq!(out, [0.0; 2]);
}

#[test]
fn stop_releases_a_blocked_producer_and_a_decoder_at_eof() {
    let buffer = playback::stream(8, 4);
    buffer.write(&[1; 6], 0);
    std::thread::scope(|s| {
        let producer = s.spawn(|| buffer.write(&[2; 4], 6));
        let waiting = s.spawn(|| buffer.request(true).action);
        buffer.stop();
        assert_eq!(producer.join().unwrap(), 6);
        assert_eq!(waiting.join().unwrap(), Action::Stop);
    });
    assert!(!buffer.read(&mut [0.0; 2], 0, 1.0));
}

#[test]
fn seek_wakes_a_decoder_waiting_at_eof() {
    let buffer = playback::stream(16, 4);
    buffer.write(&[1; 8], 0);
    assert!(buffer.read(&mut [0.0; 4], 0, 1.0));
    std::thread::scope(|s| {
        let request = s.spawn(|| buffer.request(true));
        assert!(buffer.read(&mut [0.0; 2], 0, 1.0));
        let seek = request.join().unwrap();
        assert_eq!(seek.action, Action::Seek);
        assert_eq!(seek.seconds, 0.25);
    });
}

#[test]
fn fades_change_per_stereo_frame_and_stop_before_suppression() {
    let mut out = [0.0; 6];
    let mut level = 0.25;
    let mut rate = 0.5;
    assert!(playback::fade(
        &mut out,
        &[1., 0.5, 2., 0.5, 3., 0.5],
        &mut level,
        &mut rate,
        1.0,
        true
    ));
    assert_eq!(out, [0.375, 0.375, 1.5, 1.5, 2.5, 2.5]);
    assert_eq!((level, rate), (1., 0.));
    rate = -0.5;
    assert!(!playback::fade(
        &mut out,
        &[1., 0., 1., 0., 1., 0.],
        &mut level,
        &mut rate,
        1.0,
        true
    ));
    assert_eq!(out, [0.875, 0.375, 1.5, 1.5, 2.5, 2.5]);
}

#[test]
fn synth_phase_is_continuous_across_buffers_and_resets_on_breaks() {
    let notes = [
        Guide {
            begin: 0.0,
            end: 1.0,
            note: 69.0,
            sleep: false,
        },
        Guide {
            begin: 1.0,
            end: 1.5,
            note: 0.0,
            sleep: true,
        },
    ];
    let mut split = [1.0; 1024];
    let mut complete = split;
    let mut phase = 0.0;
    for block in split.chunks_mut(256) {
        playback::synth(block, &notes, 0.25, &mut phase, 48000.0);
    }
    playback::synth(&mut complete, &notes, 0.25, &mut 0.0, 48000.0);
    assert_eq!(complete, split);
    assert_ne!(phase, 0.0);
    assert!(split.as_chunks::<2>().0.iter().all(|s| s[0] == s[1]));
    let mut silence = [1.0; 2];
    playback::synth(&mut silence, &notes, 1.25, &mut phase, 48000.0);
    assert_eq!(silence, [0.3; 2]);
    assert_eq!(phase, 0.0);
}

#[test]
fn video_dimensions_and_texture_padding() {
    for (width, height) in [(0, 480), (1, -1), (i32::MAX, 1), (2, 16385), (16384, 16384)] {
        assert!(playback::rgb_frame(width, height, 0.0).is_err());
    }
    assert!(playback::rgb_frame(1, 1, f64::NAN).is_err());
    let frame = playback::rgb_frame(641, 360, 1.0).unwrap();
    assert_eq!((frame.width, frame.height), (656, 360));
    assert!(frame.pixels.len() >= 656 * 360 * 3);
    assert!(frame.pixels.iter().all(|&b| b == 0));
}

#[test]
fn video_frame_boundaries_gap_and_fade() {
    let queue = playback::video_queue(0.25);
    for t in [1.0, 1.25, 1.5, 1.75, 2.0] {
        queue.push(playback::rgb_frame(2, 1, t).unwrap());
    }
    assert!(queue.take(f64::NAN).pixels.is_empty());
    assert!(queue.take(0.5).pixels.is_empty());
    assert_eq!(queue.take(1.0).timestamp, 1.0);
    assert_eq!(queue.take(1.0).timestamp, 1.25);
    assert_eq!(queue.take(1.7).timestamp, 1.75);
    assert_eq!(queue.fade_target(0.75, 1.0), 1.2);
    assert_eq!(queue.fade_target(0.75, 0.5), -0.5);
    assert_eq!(queue.take(1.75).timestamp, 2.0);
    queue.push(Default::default());
    assert!(queue.take(2.0).pixels.is_empty());
}

#[test]
fn video_seeks_replace_queued_frames_and_cancel_pending_writes() {
    let queue = playback::video_queue(0.0);
    for i in 0..20 {
        queue.push(playback::rgb_frame(1, 1, f64::from(i)).unwrap());
    }
    std::thread::scope(|s| {
        let writer = s.spawn(|| queue.push(playback::rgb_frame(1, 1, 20.0).unwrap()));
        assert!(queue.take(8.0).pixels.is_empty());
        writer.join().unwrap();
    });
    let request = queue.request(false);
    assert_eq!(request.action, Action::Seek);
    assert_eq!(request.seconds, 8.0);
    assert!(queue.take(8.0).pixels.is_empty());
    assert!(queue.take(4.0).pixels.is_empty());
    assert_eq!(queue.request(true).action, Action::Seek);
    assert!(queue.take(8.0).pixels.is_empty());
    assert_eq!(queue.request(false).action, Action::Decode);
    std::thread::scope(|s| {
        let reader = s.spawn(|| queue.request(true));
        queue.stop();
        assert_eq!(reader.join().unwrap().action, Action::Stop);
    });
}

#[test]
fn preview_beats_are_delivered_once_to_the_originating_song() {
    use performous_core::playback::preview_beats;
    let first = preview_beats(5.0, false);
    let next = preview_beats(30.0, true);
    std::thread::scope(|scope| {
        scope.spawn(|| first.publish(&[1.5, 2.0], 0.5));
        scope.spawn(|| next.publish(&[1.5, 2.0], 0.5));
    });
    assert_eq!(first.take_beats(), [5.5, 6.0, 6.5, 7.0]);
    assert_eq!(next.take_beats(), [31.5, 32.0]);
    assert!(first.take_beats().is_empty());
    first.publish(&[1.5, 2.0], 0.5);
    assert_eq!(first.take_beats(), [6.5, 7.0]);
}

#[test]
fn preview_rejects_bad_detector_values_and_unbounded_extrapolation() {
    use performous_core::playback::preview_beats;
    let p = preview_beats(f64::NAN, false);
    p.publish(&[f64::NAN, f64::INFINITY], 0.0);
    assert!(p.take_beats().is_empty());
    p.publish(&[1.0], 1e-12);
    let beats = p.take_beats();
    assert!(beats.len() <= 2_160_128 / 768 + 1);
    assert_eq!(beats.last(), Some(&1.0));
}

#[test]
fn short_clips_finish_preloading_at_eof_and_seeks_wait_for_new_data() {
    let buffer = playback::stream(256, 4);
    buffer.write(&[32767; 12], 0);
    assert!(!buffer.prepare(0));
    std::thread::scope(|s| {
        let decoder = s.spawn(|| buffer.request(true));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !buffer.prepare(0) {
            if std::time::Instant::now() >= deadline {
                buffer.stop();
                panic!("short clip stuck waiting for more samples");
            }
            std::thread::yield_now();
        }
        let mut frame = [0.; 4];
        assert!(buffer.read(&mut frame, 0, 1.));
        assert_eq!(frame, [1.; 4]);
        assert!(!buffer.prepare(0));
        assert_eq!(decoder.join().unwrap().action, Action::Seek);
        assert!(!buffer.prepare(0));
        buffer.write(&[16384; 18], 0);
        assert!(buffer.prepare(0));
    });
}

#[test]
fn a_reader_releases_the_producer_only_below_half_capacity() {
    use std::{sync::mpsc, time::Duration};

    let buffer = playback::stream(16, 8);
    buffer.write(&[1; 12], 0);
    std::thread::scope(|s| {
        let (sent, received) = mpsc::channel();
        let writer = &buffer;
        s.spawn(move || sent.send(writer.write(&[2; 4], 12)).unwrap());
        let first = buffer.read(&mut [0.; 4], 0, 1.);
        let at_half = received.recv_timeout(Duration::from_millis(20));
        let second = buffer.read(&mut [0.; 2], 4, 1.);
        let below_half = received.recv_timeout(Duration::from_secs(2));
        // Release a stranded producer even if a notification regresses.
        buffer.stop();
        assert!(first && second);
        assert_eq!(at_half, Err(mpsc::RecvTimeoutError::Timeout));
        assert_eq!(below_half, Ok(12));
    });
}

#[test]
fn video_countdown_preserves_first_picture_and_never_seeks_before_zero() {
    let queue = playback::video_queue(-0.25);
    queue.push(playback::rgb_frame(2, 1, 0.0).unwrap());
    for time in [-5., -0.9, 0., 0.24] {
        assert!(queue.take(time).pixels.is_empty());
        assert_eq!(queue.request(false).action, Action::Decode);
    }
    assert!(!queue.take(0.25).pixels.is_empty());
    queue.take(2.5);
    queue.take(-1.);
    let rewind = queue.request(false);
    assert_eq!(rewind.action, Action::Seek);
    assert_eq!(rewind.seconds, 0.);
    queue.take(-0.5);
    assert_eq!(queue.request(false).action, Action::Decode);
}

#[test]
fn full_level_mix_matches_the_stereo_fade_loop_bit_for_bit() {
    // All signed PCM values plus a trailing left sample.
    let mut pcm: Vec<_> = (i16::MIN..=i16::MAX)
        .map(|s| f32::from(s) / 32767.)
        .collect();
    pcm.push(-0.);
    for percent in [0, 1, 37, 73, 100, 147] {
        let volume = percent as f32 / 100.;
        for suppress in [false, true] {
            let mut actual: Vec<_> = (0..pcm.len())
                .map(|i| [-0., -0.75, 0.125, 0.][i % 4])
                .collect();
            let mut expected = actual.clone();
            for (dest, sample) in expected.iter_mut().zip(&pcm) {
                *dest += (f64::from(*sample) * 1.0 * f64::from(volume)) as f32;
            }
            if suppress {
                for pair in expected.as_chunks_mut::<2>().0 {
                    *pair = [pair[0] - pair[1]; 2];
                }
            }
            let (mut level, mut rate) = (1., 0.);
            assert!(playback::fade(
                &mut actual,
                &pcm,
                &mut level,
                &mut rate,
                volume,
                suppress
            ));
            assert_eq!((level, rate), (1., 0.));
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
            );
        }
    }
}

#[test]
fn stereo_ramps_match_the_scalar_loop_at_block_boundaries() {
    let source = [-0.75, 0.6, 0.4, -0.5, 0., -0., 0.71, 0.47, 0.9];
    for (start, delta) in [
        (0.8, 0.1),
        (0.25, -0.125),
        (0., 0.001),
        (1., -0.01),
        (0.71, 0.),
    ] {
        for input in 0..=source.len() {
            for length in 0..=source.len() {
                for suppress in [false, true] {
                    let volume = 0.73_f32;
                    let mut expected = vec![-0.037_f32; length];
                    let mut actual = expected.clone();
                    let (mut gain, mut speed) = (start, delta);
                    let mut playing = true;
                    for (i, sample) in source[..input].iter().take(length).enumerate() {
                        if i % 2 == 0 {
                            gain += speed;
                            if gain <= 0. {
                                playing = false;
                                break;
                            }
                            if gain > 1. {
                                gain = 1.;
                                speed = 0.;
                            }
                        }
                        expected[i] += (f64::from(*sample) * gain * f64::from(volume)) as f32;
                    }
                    if suppress && playing {
                        for pair in expected.as_chunks_mut::<2>().0 {
                            *pair = [pair[0] - pair[1]; 2];
                        }
                    }
                    let (mut level, mut rate) = (start, delta);
                    let result = playback::fade(
                        &mut actual,
                        &source[..input],
                        &mut level,
                        &mut rate,
                        volume,
                        suppress,
                    );
                    assert_eq!((result, level, rate), (playing, gain, speed));
                    assert!(
                        actual
                            .iter()
                            .zip(expected)
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                }
            }
        }
    }
}
