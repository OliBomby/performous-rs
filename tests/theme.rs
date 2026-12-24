use performous::graph::{color, text_theme};

#[test]
fn shipped_score_template_preserves_coordinates_and_font() {
    let style = text_theme(include_str!("../data/themes/default/score_txt.svg")).unwrap();
    assert_eq!((style.width, style.height), (800.0, 600.0));
    assert_eq!((style.x, style.y), (277.86353, 317.25027));
    assert_eq!(style.font_size, 30.0);
    assert_eq!(style.font_family, "Goblin");
    assert_eq!(style.font_weight, "bold");
    assert_eq!(style.anchor, "start");
    assert_eq!(style.fill, [1.0; 4]);
    assert_eq!(style.stroke, [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(style.miter_limit, 4.0);
}

#[test]
fn performous_plus_labels_keep_explicitly_disabled_outlines() {
    for xml in [
        include_str!("../data/themes/performous+ (Black)/mainmenu_option_selected.svg"),
        include_str!("../data/themes/performous+ (Colors)/songs_order.svg"),
    ] {
        let style = text_theme(xml).unwrap();
        assert!(style.stroke_width > 0.);
        assert_eq!(style.stroke[3], 0.);
        assert!(style.fill[3] > 0.);
    }
}

#[test]
fn only_a_new_stroke_paint_can_override_none() {
    let stroke = |style| {
        let xml = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50">
                <text x="0" y="0" style="{style}"/>
            </svg>"#
        );
        text_theme(&xml).unwrap().stroke
    };
    assert_eq!(stroke("stroke:none;stroke-opacity:1"), [0.; 4]);
    assert_eq!(stroke("stroke-opacity:1;stroke:none"), [0.; 4]);
    assert_eq!(
        stroke("stroke: none; stroke: red; stroke-opacity: 0.5"),
        [1., 0., 0., 0.5]
    );
    assert_eq!(
        stroke("stroke:black;stroke-opacity:0;stroke-opacity:0.5"),
        [0., 0., 0., 0.5]
    );
}

#[test]
fn svg_namespace_and_property_order_control_text_style() {
    let xml = r##"<s:svg xmlns:s="http://www.w3.org/2000/svg" width="10,5px" height="6px">
        <text x="999" y="999" style="fill:red"/>
        <s:g><s:text x="-3.125" style="font-size:10.8px;font-family:A &amp; B;fill-opacity:0.2;fill:#123456;stroke:green;stroke-opacity:0.35;text-anchor:middle"/></s:g>
        <s:text x="8" y="2"/>
    </s:svg>"##;
    let style = text_theme(xml).unwrap();
    assert!(text_theme(&xml.replace("6px", "6em")).is_err());
    assert_eq!(
        (style.width, style.height, style.x, style.y),
        (10.5, 6.0, -3.125, 2.0)
    );
    assert_eq!(style.font_family, "A & B");
    assert_eq!(style.font_size, 10.0);
    assert_eq!(style.fill, color("#123456").channels);
    assert_eq!(style.stroke[3], 0.35);
    assert_eq!(style.anchor, "middle");
    assert!(
        text_theme(&xml.replace(" y=\"2\"", ""))
            .unwrap_err()
            .ends_with(" y")
    );
}

#[test]
fn lyric_zoom_keeps_centers_and_clips_to_the_original_screen_edge() {
    use performous::graph::{text_layout, types::TextPart};
    let syllable = TextPart {
        width: 200.0,
        height: 50.0,
        factor: 1.0,
        center: 0.0,
    };
    let mut parts = [syllable, syllable];
    let size = text_layout(&mut parts, 0.0, 2, true, 1000.0);
    assert_eq!((size.width, size.height), (0.4, 0.05));
    let mut zoom = [
        TextPart {
            factor: 2.0,
            ..syllable
        },
        syllable,
    ];
    text_layout(&mut zoom, 0.0, 2, true, 1000.0);
    assert_eq!(zoom[0].center, parts[0].center);
    assert_eq!(zoom[0].width, 2.0 * parts[0].width);
    assert_eq!(zoom[1].center, parts[1].center);
    let size = text_layout(&mut [syllable], 0.4, 1, false, 1000.0);
    assert_eq!(size.width, 0.48f32 - 0.4);
    assert_eq!(text_layout(&mut [], 0.0, 0, false, 1000.0).height, 0.0);
}

#[test]
fn lyric_highlights_grow_in_place_without_adding_spacing_or_clipping() {
    use performous::graph::{text_layout, types::TextPart};
    for widths in [
        [80., 300.],
        [300., 80.],
        [5., 2000.],
        [2000., 5.],
        [1400., 0.],
    ] {
        let mut parts = widths.map(|width| TextPart {
            width,
            height: 50.,
            factor: 1.,
            center: 0.,
        });
        let mut plain = parts;
        text_layout(&mut plain, 0., 2, true, 1366.);
        if widths[1] != 0. {
            let gap = plain[1].center - plain[0].center - (plain[0].width + plain[1].width) / 2.;
            assert!(gap.abs() < 1e-6);
        }
        for part in &mut parts {
            part.factor = 1.1;
        }
        text_layout(&mut parts, 0., 2, true, 1366.);
        for (highlighted, normal) in parts.iter().zip(plain) {
            assert_eq!(highlighted.center, normal.center);
            assert!((highlighted.width - normal.width * 1.1).abs() < 1e-6);
            assert!((highlighted.height - normal.height * 1.1).abs() < 1e-6);
            assert!(highlighted.center.abs() + highlighted.width / 2. <= 0.48 + 1e-6);
        }
    }
}

#[test]
fn tab_stops_measure_only_nonempty_fields_within_the_original_limits() {
    use performous::graph::{cells, font, tab_stops};
    let text = "heading\n\n夏\t\t42\n\tb\tc\t\n";
    let mut cols = cells(text.as_bytes());
    assert_eq!(
        cols.iter()
            .map(|c| &text[c.start..c.start + c.len])
            .collect::<Vec<_>>(),
        ["夏", "42", "b", "c"]
    );
    for (cell, width) in cols.iter_mut().zip([10.25, 8.0, 5.0, 9.5]) {
        cell.width = width;
    }
    let tabs = tab_stops(&cols, 2.0, 3.0);
    assert_eq!(&tabs.positions[..tabs.count], &[24, 46]);
    assert_eq!(cells("foo\tbar\n".repeat(33).as_bytes()).len(), 64);
    assert_eq!(cells("foo\t".repeat(33).as_bytes()).len(), 32);
    let font = font("middle", "bolder", "italic", 30.0, 0.75, 1.5).unwrap();
    assert_eq!((font.alignment, font.weight, font.style), (1, 800, 2));
    assert_eq!((font.absolute_size, font.border), (92160.0, 2.25));
}

fn sung(words: &[&str]) -> performous::charts::types::VocalLine {
    use performous::charts::types::{Syllable, VocalLine};
    let mut track = VocalLine::default();
    for word in words {
        track.append(Syllable {
            text: (*word).to_owned(),
            ..Default::default()
        });
    }
    track
}

#[test]
fn lyric_lookalikes_follow_the_word_across_notes_and_keep_highlight_boundaries() {
    use performous::graph::types::{Line, TextRun};
    let track = sung(&["kutе", " е", "", "gai", " С", "о", "оl!", " café"]);
    let mut line = Line {
        zoom: vec![1.; 8],
        ..Default::default()
    };
    let mut run = TextRun::default();
    assert!(run.update_lyrics(&track, &line));
    assert_eq!(run.bytes, "kute egai Cool! café".as_bytes());
    assert_eq!(
        run.glyphs.iter().map(|g| g.end).collect::<Vec<_>>(),
        [4, 6, 6, 9, 11, 12, 15, 21]
    );
    assert_eq!(track.syllable(1), " е");
    line.zoom[1] = 1.1;
    assert!(!run.update_lyrics(&track, &line));
    assert_eq!(run.glyphs[1].factor, 1.1);
    assert!(run.update_label(track.text.as_bytes()));
    assert_eq!(run.bytes, track.text.as_bytes());
}

#[test]
fn lyric_lookalikes_leave_cyrillic_words_and_other_scripts_intact() {
    use performous::graph::types::{Line, TextRun};
    let track = sung(&[
        "Hello,сосна ",
        "СОС мир ",
        "ЯзыкA ",
        "歌 αβ ",
        "рор song",
        " Сafé Noёl",
    ]);
    let line = Line {
        zoom: vec![1.; 6],
        ..Default::default()
    };
    let mut run = TextRun::default();
    assert!(run.update_lyrics(&track, &line));
    assert_eq!(
        str::from_utf8(&run.bytes).unwrap(),
        "Hello,сосна СОС мир ЯзыкA 歌 αβ рор song Café Noël"
    );
}

#[test]
fn lyric_cache_reuses_measured_syllables_and_updates_zoom_on_every_frame() {
    use performous::graph::types::{Line, TextRun};
    let mut run = TextRun::default();
    let track = sung(&["ignored", "dé", "", "jà", "vu"]);
    let mut line = Line {
        start: 1,
        zoom: vec![1.0, 1.0, 1.0],
        ..Default::default()
    };
    assert!(run.update_lyrics(&track, &line));
    assert_eq!(run.bytes, "déjà".as_bytes());
    assert_eq!(
        run.glyphs.iter().map(|g| g.end).collect::<Vec<_>>(),
        [3, 3, 6]
    );
    for g in &mut run.glyphs {
        g.width = 12.;
        g.height = 9.;
    }
    run.place_text(-0.2, 1, 800.);
    let before = run.parts[2].center;
    let allocation = run.parts.as_ptr();
    line.zoom[0] = 1.1;
    assert!(!run.update_lyrics(&track, &line));
    run.place_text(-0.2, 1, 800.);
    assert_eq!(run.parts[0].factor, 1.1);
    assert_eq!(run.parts[2].center, before);
    assert_eq!(run.parts.as_ptr(), allocation);
    assert_eq!(run.glyphs[0].width, 12.);
    line.start = 2;
    assert!(run.update_lyrics(&track, &line));
    assert_eq!(run.bytes, "jàvu".as_bytes());
}

#[test]
fn cache_identity_includes_part_count_and_concatenated_bytes() {
    use performous::graph::types::{Line, TextRun};
    let mut run = TextRun::default();
    let line = Line {
        zoom: vec![1., 1.],
        ..Default::default()
    };
    assert!(run.update_lyrics(&sung(&["abc", "d"]), &line));
    assert!(!run.update_lyrics(&sung(&["ab", "cd"]), &line));
    assert_eq!(run.glyphs[0].end, 3);
    assert!(run.update_label(b"abcd"));
    assert!(!run.update_label(b"abcd"));
    assert!(run.update_label(b"\xff\0"));
    assert_eq!(run.bytes, [255, 0]);
    assert!(run.update_label(b""));
    assert!(!run.update_label(b""));
    assert!(run.update_lyrics(&sung(&[]), &Line::default()));
    assert!(run.glyphs.is_empty());
}

#[test]
fn svg_origin_and_stroke_options_preserve_desktop_alignment_and_cairo_codes() {
    use performous::graph::types::{Align, TextTheme};
    let mut style = TextTheme {
        width: 800.,
        height: 600.,
        x: 200.,
        y: 400.,
        font_weight: "normal".into(),
        font_style: "oblique".into(),
        join: "BeVeL".into(),
        cap: "SQUARE".into(),
        ..Default::default()
    };
    for (anchor, align, pango) in [
        ("start", Align::Left, 0),
        ("middle", Align::Center, 1),
        ("center", Align::AsIs, 1),
        ("end", Align::Right, 2),
    ] {
        style.anchor = anchor.into();
        let origin = style.origin();
        assert_eq!((origin.x, origin.y, origin.align), (-0.25, 0.125, align));
        let font = style.raster_font(2.).unwrap();
        assert_eq!((font.alignment, font.join, font.cap), (pango, 2, 2));
    }
    for (value, code) in [("round", 1), ("ROUND", 1), ("unrecognized", 0)] {
        style.join = value.into();
        style.cap = value.into();
        let font = style.raster_font(1.).unwrap();
        assert_eq!((font.join, font.cap), (code, code));
    }
    style.anchor = "unrecognized".into();
    assert_eq!(style.origin().align, Align::AsIs);
    assert!(style.raster_font(1.).is_err());
}
