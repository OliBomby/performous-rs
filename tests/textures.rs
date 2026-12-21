use performous::textures::{new_jobs, resize_pixels, types::Raster};

#[test]
fn cancellation_covers_pending_decoding_and_completed_uploads() {
    let queue = new_jobs();
    let pending = queue.enqueue(b"a").unwrap();
    let decoding = queue.enqueue(b"b").unwrap();
    queue.cancel(pending);
    assert_eq!(queue.wait().ticket, decoding);
    queue.cancel(decoding);
    let same = queue.enqueue(b"b").unwrap();
    assert!(same > decoding);
    queue.finish(Raster {
        ticket: decoding,
        ..Default::default()
    });
    assert!(queue.take_ready().is_empty());
    let load = queue.wait();
    assert_eq!(load.ticket, same);
    assert_eq!(load.path, b"b");
    queue.finish(Raster {
        ticket: same,
        ..Default::default()
    });
    queue.cancel(same);
    assert!(queue.take_ready().is_empty());
}

#[test]
fn completion_moves_the_original_allocation_and_is_applied_once() {
    let queue = new_jobs();
    let ticket = queue.enqueue(b"card").unwrap();
    let empty = queue.enqueue(b"").unwrap();
    assert_eq!(queue.wait().ticket, ticket);
    let pixels = vec![42; 640 * 480 * 4];
    let allocation = pixels.as_ptr();
    queue.finish(Raster {
        ticket,
        pixels,
        width: 640,
        height: 480,
        ..Default::default()
    });
    let batch = queue.take_ready();
    let result = &batch[0];
    assert_eq!(
        (result.ticket, result.width, result.height),
        (ticket, 640, 480)
    );
    assert_eq!(result.pixels.as_ptr(), allocation);
    assert_eq!(batch[1].ticket, empty);
    assert!(queue.take_ready().is_empty());
}

#[test]
fn stopping_interrupts_idle_work_and_drops_inflight_and_pending_results() {
    let queue = new_jobs();
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| queue.wait());
        queue.stop();
        assert_eq!(handle.join().unwrap().ticket, 0);
    });
    let queue = new_jobs();
    let ticket = queue.enqueue(b"a").unwrap();
    queue.enqueue(b"b").unwrap();
    let load = queue.wait();
    assert_eq!(load.ticket, ticket);
    queue.stop();
    queue.finish(Raster {
        ticket,
        ..Default::default()
    });
    assert!(queue.take_ready().is_empty());
    assert_eq!(queue.wait().ticket, 0);
    assert!(queue.enqueue(b"c").is_err());
}

#[test]
fn allocation_failure_does_not_destroy_existing_pixels() {
    let mut pixels = vec![42, 43];
    assert!(resize_pixels(&mut pixels, usize::MAX).is_err());
    resize_pixels(&mut pixels, 4).unwrap();
    assert_eq!(pixels, [42, 43, 0, 0]);
}

#[test]
fn camera_replaces_pending_frames_preserves_bgr_and_aligns_rows_for_upload() {
    use performous::textures::{camera, types::Format};
    let c = camera();
    c.pause(false);
    assert!(c.submit(1, 2, usize::MAX, &[0; 7]).is_err());
    assert!(c.submit(1, 2, 3, &[0; 5]).is_err());
    assert!(c.submit(1, 2, 0, &[0; 9]).is_err());
    c.submit(1, 2, 3, &[0; 6]).unwrap();
    c.submit(1, 2, 5, &[1, 2, 3, 99, 99, 4, 5, 6]).unwrap();
    let first = c.take();
    assert_eq!(first.format, Format::Bgr);
    assert_eq!(first.pixels, [1, 2, 3, 0, 4, 5, 6, 0]);
    assert_eq!(c.take().width, 0);
    let allocation = first.pixels.as_ptr();
    c.recycle(first.pixels);
    c.submit(1, 2, 3, &[9; 6]).unwrap();
    assert_eq!(c.take().pixels.as_ptr(), allocation);
    c.submit(1, 2, 3, &[9; 6]).unwrap();
    c.pause(true);
    assert_eq!(c.take().width, 0);
    c.shutdown();
    assert!(!c.sleep());
    assert!(!c.running());
}

#[test]
fn texture_strips_match_the_glm_reference_for_all_layout_modes() {
    use performous::textures::types::{Anchor, Layout, Sizing, Uv, Wrap};
    let mut state = 42u32;
    let mut sample = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        ((state >> 16) as i32 - 32768) as f32 / 19435.
    };
    let mut hash = 14695981039346656037u64;
    let mut mix = |value: f32| {
        hash = (hash ^ u64::from(value.to_bits())).wrapping_mul(1099511628211);
    };
    let modes = [
        Sizing::Width,
        Sizing::Height,
        Sizing::Inside,
        Sizing::Outside,
        Sizing::Stretch,
    ];
    let anchors = [Anchor::Center, Anchor::Start, Anchor::End];
    let virtual_height = 720. / 1280.;
    for i in 0..10000 {
        let mut d = Layout {
            aspect: 2. + sample(),
            x: sample(),
            y: sample(),
            width: 0.,
            height: 0.,
            screen: anchors[i / 5 % 3],
            horizontal: anchors[i / 15 % 3],
            vertical: anchors[i / 45 % 3],
        };
        d.resize(modes[i % 5], 2. + sample(), 2. + sample());
        let uv = Uv {
            left: sample(),
            top: sample(),
            right: sample(),
            bottom: sample(),
        };
        let matrix: [f32; 9] = std::array::from_fn(|_| sample());
        let strip = d.quad(
            virtual_height,
            uv,
            i % 3 == 1,
            if i % 3 == 2 { &matrix } else { &[] },
        );
        for value in [
            d.aspect,
            d.width,
            d.height,
            d.left(),
            d.top(virtual_height),
            f32::from(strip.wrap == Wrap::Repeat),
        ] {
            mix(value);
        }
        for vertex in strip.vertices {
            for value in vertex.position.into_iter().chain(vertex.uv) {
                mix(value);
            }
            assert_eq!(vertex.color, [1.; 4]);
            assert_eq!(vertex.normal, [0.; 3]);
        }
    }
    // Reference dimensions and transformed coordinates with the same input sequence.
    assert_eq!(hash, 0x26fb8f92b2c1f4e6);
}

#[test]
fn progress_and_level_meters_keep_anchored_and_sliding_end_caps() {
    use performous::textures::types::{Direction, Gauge};
    let mut bar = Gauge {
        direction: Direction::Horizontal,
        begin: 0.125,
        end: 0.25,
        sliding: false,
    };
    let horizontal = bar.fill(0.5, 8., 16.).unwrap();
    assert_eq!(
        (horizontal.x, horizontal.uv.left, horizontal.uv.right),
        (0., 0.125, 0.4375)
    );
    bar.sliding = true;
    let empty = bar.fill(-1., 8., 16.).unwrap();
    assert_eq!((empty.x, empty.uv.left, empty.uv.right), (-5., 0.75, 1.));
    bar.direction = Direction::Vertical;
    let vertical = bar.fill(0.5, 8., 16.).unwrap();
    assert_eq!(
        (vertical.y, vertical.uv.top, vertical.uv.bottom),
        (5., 0., 0.5625)
    );
    bar.sliding = false;
    let full = bar.fill(2., 8., 16.).unwrap();
    assert_eq!((full.y, full.uv.top, full.uv.bottom), (0., 0.25, 0.875));
    bar.direction = Direction::Circular;
    assert!(bar.fill(1., 8., 16.).is_err());
}

#[test]
fn fills_and_song_icons_keep_distinct_strip_orders() {
    use performous::textures::{solid, song_icon};
    let loading = solid(2., 1., 4., -1.).vertices;
    assert_eq!(loading[1].position, [4., 1., 0.]);
    assert_eq!(loading[2].position, [2., -1., 0.]);
    assert!(
        loading
            .iter()
            .all(|v| v.uv == [0.; 2] && v.normal == [0.; 3] && v.color == [1.; 4])
    );
    for sprite in 1..=8 {
        let icon = song_icon(sprite, 2., -1., 4., 1.).vertices;
        assert_eq!(icon[1].position, [2., 1., 0.]);
        assert_eq!(icon[2].position, [4., -1., 0.]);
        assert_eq!(icon[1].uv, [f32::from(sprite - 1) / 8., 1.]);
        assert_eq!(icon[2].uv, [f32::from(sprite) / 8., 0.]);
    }
}

#[test]
fn full_width_video_only_builds_mipmaps_that_can_be_sampled() {
    use performous::textures::video_levels;
    for (width, expected) in [
        (320, 0),
        (640, 0),
        (656, 1),
        (960, 1),
        (1280, 1),
        (1920, 2),
        (2560, 2),
        (3840, 3),
        (16384, 4),
    ] {
        assert_eq!(video_levels(width, 640., false), expected);
    }
    assert_eq!(video_levels(1920, 1920., false), 0);
    assert_eq!(video_levels(1920, 1919.99, false), 1);
    assert_eq!(video_levels(1920, 1920., true), 4);
    for extent in [0., -1., f32::NAN, f32::INFINITY] {
        assert_eq!(video_levels(640, extent, false), 4);
    }
}

#[test]
fn streamed_storage_reuses_only_compatible_base_images_and_grows_on_resize() {
    use performous::textures::types::{Format, Storage};
    let mut image = Storage::default();
    let first = image.upload(1920, 1080, Format::Rgb, false, 0).unwrap();
    assert!(!first.reuse);
    assert!(!first.swap);
    assert_eq!(first.channels, 0x1907);
    assert_eq!(first.internal_format, 0x8c42);
    assert!(first.set_max_level);
    assert_eq!(first.element, 0x1401);
    assert!(!image.extend_levels(0));
    assert!(image.extend_levels(2));
    assert!(!image.extend_levels(1));
    let more = image.upload(1920, 1080, Format::Bgr, false, 1).unwrap();
    assert!(more.reuse && more.swap);
    assert_eq!(more.channels, 0x80e0);
    assert_eq!(image.levels, 1);
    let resize = image.upload(1280, 720, Format::Rgba, false, 0).unwrap();
    assert!(!resize.reuse);
    let alpha = image.upload(1280, 720, Format::Argb, true, 4).unwrap();
    assert!(!alpha.reuse);
    assert!(alpha.swap);
    assert_eq!(alpha.channels, 0x80e1);
    assert_eq!(alpha.internal_format, 0x1908);
    assert!(!alpha.set_max_level);
    assert_eq!(alpha.element, 0x8035);
    assert!(image.upload(u32::MAX, 1, Format::Rgb, false, 0).is_err());
    assert_eq!(image.width, 1280);
}

#[test]
fn texture_worker_returns_failed_tickets_and_joins_cleanly() {
    use performous::textures::worker;
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let worker = worker().unwrap();
    let queue = worker.jobs();
    let first = queue.enqueue(b"first.missing").unwrap();
    let second = queue.enqueue(b"second.missing").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut frames = Vec::new();
    while frames.len() < 2 && Instant::now() < deadline {
        frames.extend(queue.take_ready());
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        frames.iter().map(|f| f.ticket).collect::<Vec<_>>(),
        [first, second]
    );
    assert!(frames.iter().all(|f| f.pixels.is_empty()));
    drop(worker);
}

#[test]
fn the_camera_worker_leaves_disabled_desktops_idle_and_joins_failed_startup() {
    use performous::textures::open_camera;
    let inactive = open_camera(4, false).unwrap();
    inactive.frames().pause(false);
    assert!(!inactive.frames().running());
    for id in [0, 3] {
        let Err(message) = open_camera(id, true) else {
            panic!("Standalone tests have no native camera");
        };
        assert_eq!(message, "Could not initialize webcam capturing!");
    }
}

#[test]
fn repeated_movie_uploads_keep_filter_state_until_a_resize_or_mode_change() {
    use performous::textures::types::{Format, Storage};
    let mut image = Storage::default();
    let first = image.upload(1920, 1080, Format::Rgb, false, 1).unwrap();
    assert!(first.configure);
    assert_eq!((first.min_filter, first.mag_filter), (0x2701, 0x2601));
    let next = image.upload(1920, 1080, Format::Bgr, false, 1).unwrap();
    assert!(next.reuse && next.swap && !next.configure);
    assert!(image.extend_levels(3));
    assert!(
        !image
            .upload(1920, 1080, Format::Rgb, false, 3)
            .unwrap()
            .configure
    );
    assert!(
        image
            .upload(1920, 1080, Format::Rgb, false, 0)
            .unwrap()
            .configure
    );
    let text = image.upload(1920, 1080, Format::Argb, true, 4).unwrap();
    assert!(text.configure && !text.reuse);
    assert_eq!(image.levels, 0);
    assert_eq!((text.min_filter, text.mag_filter), (0x2601, 0x2600));
    assert!(
        !image
            .upload(1920, 1080, Format::Argb, true, 4)
            .unwrap()
            .configure
    );
    assert!(
        image
            .upload(1280, 720, Format::Rgb, false, 0)
            .unwrap()
            .configure
    );
}

#[test]
fn moving_a_texture_keeps_its_screen_anchor_until_explicitly_reset() {
    use performous::textures::layout;
    let mut image = layout(2.0);
    image.fixed_width(0.5).left_at(-0.25).screen_top(0.125);
    assert_eq!((image.left(), image.top(0.75)), (-0.25, -0.25));
    image.centered(0.25, 0.125).fixed_height(0.125);
    assert_eq!((image.left(), image.top(0.75)), (0.125, -0.3125));
    image
        .right_at(0.0)
        .screen_bottom(-0.125)
        .fit_inside(0.25, 0.5);
    assert_eq!((image.left(), image.top(0.75)), (-0.25, 0.125));
    image
        .shift(0.125, -0.0625)
        .screen_center(0.0)
        .bottom_at(0.125);
    assert_eq!((image.left(), image.top(0.75)), (-0.125, 0.0));
    image.middle(0.).top_at(0.25).stretch(0.75, 0.25);
    assert_eq!(
        (image.left(), image.top(0.75), image.aspect),
        (-0.375, 0.25, 3.0)
    );
}
