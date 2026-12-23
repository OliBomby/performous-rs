use performous::display::{
    background, channels, drawable, place, projection, separation, stereo,
    types::{Extent, Rect},
    viewports,
};

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn placement_fits_windows_with_negative_desktop_origins() {
    let displays = [rect(-1920, 0, 1920, 1080), rect(0, 0, 1280, 720)];
    let window = rect(-1800, 40, 640, 360);
    let p = place(&displays, window).unwrap();
    assert_eq!(p.window, window);
    assert!(!p.moved && !p.resized);
    assert_eq!(
        place(&displays, rect(-2600, 100, 640, 360)).unwrap().window,
        rect(-1920, 100, 640, 360)
    );
    let p = place(&displays[1..], rect(100, 50, 1600, 900)).unwrap();
    assert!(p.resized);
    assert_eq!(p.window, rect(0, 0, 1280, 720));
    assert_eq!(
        place(&displays, rect(1200, 0, 640, 360)).unwrap().window,
        rect(640, 0, 640, 360)
    );
    assert!(place(&[], window).is_err());
    assert!(place(&[Rect::default()], window).is_err());
}

#[test]
fn aspect_caps_hdmi_frame_packing_and_regular_top_bottom() {
    assert_eq!(
        drawable(2560, 720),
        Extent {
            width: 1286.,
            height: 720.
        }
    );
    assert_eq!(
        drawable(800, 1200),
        Extent {
            width: 800.,
            height: 640.
        }
    );
    assert_eq!(
        drawable(0, 0),
        Extent {
            width: 1.,
            height: 1.
        }
    );
    let v = viewports(2561, 720, drawable(2561, 720), false);
    assert_eq!(v.x, 637.5);
    assert_eq!(v.y, 0.);
    for (w, h, eye, top) in [(1280, 1470, 720., 750.), (1920, 2205, 1080., 1125.)] {
        let v = viewports(w, h, drawable(w, h), true);
        assert_eq!(v.y, top);
        assert_eq!(
            v.eye,
            Extent {
                width: w as f32,
                height: eye
            }
        );
        assert_eq!(v.canvas, v.eye);
    }
    let v = viewports(1920, 1080, drawable(1920, 1080), true);
    assert_eq!(v.y, 540.);
    assert_eq!(v.eye.height, 540.);
    assert_eq!(v.canvas.height, 1080.);
}

#[test]
fn stereo_fallback_warns_once_until_the_option_is_disabled() {
    let mut warned = false;
    assert!(stereo(true, false, 0, false, &mut warned).warn);
    assert!(!stereo(true, false, 0, false, &mut warned).warn);
    assert!(!stereo(false, false, 0, false, &mut warned).enabled);
    assert!(stereo(true, false, 0, false, &mut warned).warn);
    assert!(stereo(true, true, 0, false, &mut warned).composite);
    assert!(stereo(true, true, 1, false, &mut warned).composite);
    assert!(!stereo(true, true, 2, false, &mut warned).enabled);
    let split = stereo(true, true, 2, true, &mut warned);
    assert!(split.enabled && !split.composite);
    assert_eq!(separation(false, 50.), 0.);
}

#[test]
fn matrices_match_original_glm_across_ten_thousand_projections() {
    let mut seed = 16u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed
    };
    let mut hash = 14695981039346656037u64;
    for i in 0..10_000 {
        let extent = drawable((next() % 4000 + 1) as i32, (next() % 4000 + 1) as i32);
        let mut offset = || (next() % 4001) as f32 - 2000.;
        let view = projection(
            extent.height / extent.width,
            offset() / 3200.,
            offset() / 3200.,
            offset() / 1000.,
        );
        for matrix in [
            view,
            background(separation(true, (i % 101) as f32)),
            channels(i % 2, i / 2 % 2 == 1),
        ] {
            for value in matrix.values {
                let bits = if value == 0. { 0 } else { value.to_bits() };
                hash = (hash ^ u64::from(bits)).wrapping_mul(1099511628211);
            }
        }
    }
    assert_eq!(hash, 0x8a11a4265942ecdc);
}

#[test]
fn desktop_gl_context_keeps_attribute_order_and_undefined_axes() {
    use performous::display::{context, window_placement};
    let setup = context(false);
    assert_eq!(setup.flags, 0x2a);
    assert_eq!(context(true).flags, 0x202a);
    assert_eq!(
        (setup.min_width, setup.min_height, setup.version),
        (640, 360, 33)
    );
    assert_eq!(
        setup
            .attributes
            .iter()
            .map(|a| (a.id, a.value))
            .collect::<Vec<_>>(),
        [
            (15, 1),
            (17, 3),
            (18, 3),
            (21, 1),
            (24, 1),
            (0, 8),
            (1, 8),
            (2, 8),
            (3, 8),
            (4, 32),
            (6, 24),
            (5, 1)
        ]
    );
    assert_eq!(setup.attributes[4].label, "SDL_GL_CONTEXT_RELEASE_BEHAVIOR");
    let display = [rect(0, 0, 1920, 1080)];
    let placed = window_placement(&display, rect(0, 10, 640, 360)).unwrap();
    assert_eq!(placed.window, rect(0x1fff0000, 10, 640, 360));
    let placed = window_placement(&display, rect(12, 0, 640, 360)).unwrap();
    assert_eq!(placed.window, rect(12, 0x1fff0000, 640, 360));
}

#[test]
fn anaglyph_eyes_sample_the_full_flipped_buffer_with_quarter_height_offsets() {
    use performous::display::composite_eye;
    for (mode, right) in [(0, false), (0, true), (1, false), (1, true)] {
        let eye = composite_eye(
            mode,
            right,
            Extent {
                width: 1279.,
                height: 1438.,
            },
        );
        let h = 1.0_f32 / (1279.0_f32 / 1438.0_f32);
        let y = if right { -0.25 * h } else { 0.25 * h } - 0.5 * h;
        assert_eq!(eye.additive, right);
        assert_eq!(eye.matrix.values, channels(mode, right).values);
        let v = eye.quad.vertices;
        assert_eq!(v[0].position, [-0.5, y, 0.]);
        assert_eq!(v[3].position, [0.5, y + h, 0.]);
        assert_eq!(v.map(|p| p.uv), [[0., 1.], [1., 1.], [0., 0.], [1., 0.]]);
        assert_eq!(eye.quad.wrap, performous::textures::types::Wrap::Clamp);
    }
}
