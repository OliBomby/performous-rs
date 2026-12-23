use performous::browser::{
    new_browser,
    types::{Key, Order},
};
use performous::input::types::{NavButton, NavMenu};
use performous::{
    charts::{cached_dance, vocal_parts},
    library::empty_chart,
};

fn rows() -> [Key<'static>; 4] {
    let data: [(&[u8], i64); 4] = [(b"z", 20), (b"B", 10), (b"z", 10), ("é".as_bytes(), -1)];
    std::array::from_fn(|index| {
        let (text, number) = data[index];
        Key {
            index,
            selected: index == 2,
            number,
            text,
        }
    })
}

#[test]
fn orders_preserve_ties_until_the_final_reversal() {
    for mode in 0..11 {
        let mut browser = new_browser(mode);
        let mut keys = rows();
        browser.arrange(&mut keys, false);
        let mut expected = match browser.order() {
            Order::Random => [3, 1, 2, 0],
            #[cfg(unix)]
            Order::Path => [1, 0, 2, 3],
            #[cfg(not(unix))]
            Order::Path => [0, 1, 2, 3],
            Order::Score | Order::MostSung | Order::FileTime => [0, 1, 2, 3],
            _ => [1, 3, 0, 2],
        };
        assert_eq!(browser.visible(), expected);
        assert_eq!(browser.visible()[browser.target()], 2);
        browser.arrange(&mut keys, true);
        expected.reverse();
        assert_eq!(browser.visible(), expected);
        assert_eq!(browser.visible()[browser.target()], 2);
    }
}

#[test]
fn text_prefix_ties_and_repeated_selections_keep_byte_order() {
    let titles: [&[u8]; 10] = [
        b"abcdefghy",
        b"abcdefghx",
        b"abcdefgh",
        b"abcdefghx",
        b"abc\0\0",
        b"abc",
        b"abc\0",
        b"",
        b"\xff",
        b"\x80",
    ];
    for mode in [1, 2, 10] {
        let mut browser = new_browser(mode);
        for descending in [false, true] {
            let mut keys: Vec<_> = titles
                .iter()
                .enumerate()
                .map(|(index, text)| Key {
                    index,
                    selected: matches!(index, 1 | 3),
                    number: 0,
                    text,
                })
                .collect();
            browser.arrange(&mut keys, descending);
            let mut expected = [7, 5, 6, 4, 2, 1, 3, 0, 9, 8];
            if descending {
                expected.reverse();
            }
            assert_eq!(browser.visible(), expected);
            assert_eq!(browser.target(), if descending { 3 } else { 5 });
        }
    }
}

#[test]
fn wrap_navigation_and_reset_on_missing_selection() {
    let mut browser = new_browser(999);
    browser.navigate(-100, true);
    assert_eq!(browser.target(), 0);
    browser.change_order(-1);
    assert_eq!(browser.order(), Order::Creator);
    browser.change_order(1);
    assert_eq!(browser.order(), Order::Random);
    browser.arrange(&mut rows(), false);
    browser.navigate(-1, false);
    assert_eq!(browser.target(), 3);
    browser.navigate(-10, true);
    assert_eq!(browser.target(), 1);
    browser.navigate(10, true);
    assert_eq!(browser.target(), 3);
    browser.arrange(&mut rows()[..2], true);
    assert_eq!(browser.target(), 0);
}

#[test]
fn all_track_combinations_and_function_key_cycles() {
    let mut browser = new_browser(0);
    for mask in 0..64 {
        let mut chart = empty_chart(0);
        let dance = mask & 1 != 0;
        let voices = (mask >> 1) & 3;
        let guitars = mask & 8 != 0;
        let drums = mask & 16 != 0;
        let keyboard = mask & 32 != 0;
        chart.vocals = vocal_parts(voices);
        if dance {
            chart.dance = cached_dance();
        }
        if guitars {
            chart.band.add_header("Guitar");
        }
        if drums {
            chart.band.add_header("Drums");
        }
        if keyboard {
            chart.band.add_header("Keyboard");
        }
        for flag in [
            true,
            dance,
            voices > 0,
            voices > 1,
            guitars,
            drums || keyboard,
            voices > 0 && guitars && (drums || keyboard),
        ] {
            assert_eq!(browser.accepts(&chart), flag);
            browser.change_kind(1);
        }
    }
    browser.change_kind(-1);
    assert_eq!(browser.kind(), 6);
    for (category, expected) in [
        (2, 2),
        (2, 3),
        (2, 0),
        (3, 4),
        (3, 5),
        (4, 6),
        (4, 0),
        (1, 1),
        (1, 0),
    ] {
        browser.cycle(category);
        assert_eq!(browser.kind(), expected);
    }
}

#[test]
fn web_queries_only_change_the_order_for_recognized_pairs() {
    use performous::browser::web_order;
    for (field, order) in [
        ("artist", Order::Artist),
        ("title", Order::Title),
        ("language", Order::Language),
        ("edition", Order::Edition),
        ("creator", Order::Creator),
    ] {
        for direction in ["ascending", "descending"] {
            let query = web_order(&format!("sort={field}&order={direction}"));
            assert!(query.valid);
            assert_eq!(query.order, order);
            assert_eq!(query.descending, direction == "descending");
        }
    }
    for query in [
        "",
        "sort=score&order=ascending",
        "sort=artist&order=asc",
        "order=ascending&sort=title",
    ] {
        assert!(!web_order(query).valid);
    }
}

#[test]
fn cancel_unwinds_jukebox_menu_search_and_filter_before_leaving() {
    use performous::browser::{
        screen,
        types::{Action, Context},
    };
    let mut picker = screen();
    picker.edit(b"query");
    let mut context = Context {
        filtered: true,
        ..Default::default()
    };
    for _ in 0..3 {
        picker.handle(NavButton::None, NavMenu::BPrev, context);
    }
    assert_eq!(picker.menu, 4);
    picker.handle(NavButton::Start, NavMenu::None, context);
    assert!(picker.jukebox);
    assert_eq!(picker.menu, 1);
    let seek = picker.handle(NavButton::None, NavMenu::BNext, context);
    assert_eq!((seek.action, seek.amount), (Action::Seek, -5));
    let page = picker.handle(NavButton::MoreUp, NavMenu::None, context);
    assert_eq!((page.action, page.amount), (Action::Advance, -10));
    picker.handle(NavButton::Cancel, NavMenu::None, context);
    assert!(!picker.jukebox);
    picker.handle(NavButton::None, NavMenu::BPrev, context);
    assert_eq!(picker.menu, 2);
    picker.handle(NavButton::Cancel, NavMenu::None, context);
    assert_eq!(picker.menu, 1);
    for expected in [Action::ClearSearch, Action::Filter, Action::Intro] {
        assert_eq!(
            picker
                .handle(NavButton::Cancel, NavMenu::None, context)
                .action,
            expected
        );
        assert!(picker.search().is_empty());
        if expected == Action::Filter {
            context.filtered = false;
        }
    }
}

#[test]
fn cancelling_clear_playlist_returns_control_to_the_song_row() {
    use performous::browser::{
        screen,
        types::{Action, Context},
    };
    let mut picker = screen();
    let ctx = Context::default();
    picker.edit(b"query");
    picker.handle(NavButton::Down, NavMenu::BNext, ctx);
    picker.handle(NavButton::Start, NavMenu::None, ctx);
    for _ in 0..3 {
        picker.handle(NavButton::Down, NavMenu::BNext, ctx);
    }
    assert_eq!(picker.popup_index(), 3); // Clear playlist
    let cancel = picker.handle(NavButton::Cancel, NavMenu::None, ctx);
    assert_eq!(cancel.action, Action::Idle);
    assert!(!picker.popup_open());
    assert_eq!(picker.search(), "query");
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::None, ctx).action,
        Action::Play
    );
}

#[test]
fn playlist_and_controller_input_priority() {
    use performous::browser::{
        screen,
        types::{Action, Context},
    };
    let mut picker = screen();
    let mut ctx = Context::default();
    picker.handle(NavButton::None, NavMenu::BNext, ctx);
    assert_eq!(picker.menu, 0);
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::None, ctx).action,
        Action::Idle
    );
    assert!(picker.popup_open());
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::ANext, ctx).action,
        Action::Idle
    );
    assert_eq!(picker.popup_index(), 1);
    assert_eq!(
        picker.handle(NavButton::Pause, NavMenu::ANext, ctx).action,
        Action::Pause
    );
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::None, ctx).action,
        Action::Shuffle
    );
    assert!(!picker.popup_open());
    picker.handle(NavButton::None, NavMenu::BNext, ctx);
    ctx.playlist_empty = true;
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::None, ctx).action,
        Action::Queue
    );
    assert_eq!(picker.menu, 1);
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::None, ctx).action,
        Action::Play
    );
    ctx.empty = true;
    assert_eq!(
        picker.handle(NavButton::Start, NavMenu::None, ctx).action,
        Action::Idle
    );
}

#[test]
fn covers_and_overlapping_instrument_sprites() {
    use performous::browser::{covers, icons, jukebox_title, pulse};
    let frame = covers(3.0, 3, 10, 0.6, 1.8);
    assert_eq!(frame.count, 8);
    assert_eq!(frame.entries[2].index, 3);
    assert_eq!(frame.entries[2].brightness, 1.8);
    assert_eq!(frame.entries[2].y, 0.3);
    assert_eq!(covers(0.0, 0, 1, 1.0, 1.0).count, 1);
    assert_eq!(covers(0.0, 0, 0, 1.0, 1.0).count, 0);
    let mut chart = empty_chart(0);
    chart.dance = cached_dance();
    chart.vocals = vocal_parts(3);
    for name in ["Guitar", "Coop guitar", "Rhythm guitar", "Bass", "Drums"] {
        chart.band.add_header(name);
    }
    let full = icons(&chart, 0.4, 0.1);
    assert_eq!(full.count, 8);
    let mut screen = performous::browser::screen();
    screen.prepare_icons(&chart, 0.4, 0.1, -0.5, 0.8);
    let vertices = screen.icon_vertices();
    assert_eq!(vertices.len(), 48);
    for (icon, group) in full.entries.iter().zip(vertices.as_chunks::<6>().0) {
        let old = performous::textures::song_icon(icon.sprite, icon.x, -0.5, icon.x + 0.1, 0.8);
        for (next, i) in group.iter().zip([0, 1, 2, 2, 1, 3]) {
            assert_eq!(next.position, old.vertices[i].position);
            assert_eq!(next.uv, old.vertices[i].uv);
            assert_eq!(next.color, old.vertices[i].color);
            assert_eq!(next.normal, old.vertices[i].normal);
        }
    }
    let previous = vertices.as_ptr();
    screen.prepare_icons(&empty_chart(0), 0., 0., 0., 0.);
    assert!(screen.icon_vertices().is_empty());
    screen.prepare_icons(&chart, 0.4, 0.1, -0.5, 0.8);
    assert_eq!(screen.icon_vertices().as_ptr(), previous);
    assert_eq!(full.entries.map(|i| i.sprite), [6, 4, 2, 2, 2, 3, 1, 1]);
    assert_eq!(pulse(0.0, 0.5, &[0.0, 0.5], true, 0.0), 2.0);
    assert_eq!(pulse(0.0, 0.25, &[0.0, 0.5], true, 0.0), 1.0);
    assert!(pulse(1.0, 0.0, &[0.0, 0.0], false, 0.0).is_finite());
    assert!(jukebox_title(2.99, 60.0, true));
    assert!(!jukebox_title(3.0, 60.0, true));
    assert!(jukebox_title(58.0, 60.0, true));
    assert!(jukebox_title(10.0, 60.0, false));
}

#[test]
fn f4_routes_arrows_to_songs_from_every_menu_and_the_playlist_popup() {
    use performous::browser::{screen, types::Action};
    for menu in 0..=4 {
        let mut picker = screen();
        let context = Default::default();
        if menu == 0 {
            picker.handle(NavButton::None, NavMenu::BNext, context);
            picker.handle(NavButton::Start, NavMenu::None, context);
            assert!(picker.popup_open());
        } else {
            for _ in 1..menu {
                picker.handle(NavButton::None, NavMenu::BPrev, context);
            }
        }
        assert_eq!(picker.menu, menu);
        picker.shortcut(61, false);
        assert!(picker.jukebox);
        for (axis, delta) in [(NavMenu::ANext, 1), (NavMenu::APrev, -1)] {
            let cmd = picker.handle(NavButton::None, axis, context);
            assert_eq!(
                (cmd.action, cmd.amount),
                (Action::Advance, delta),
                "menu {menu}"
            );
        }
        picker.shortcut(61, false);
        assert!(!picker.popup_open());
        assert_eq!(picker.menu, 1);
    }
}

#[test]
fn jukebox_keeps_backspace_and_blocks_filter_shortcuts() {
    use performous::browser::{screen, types::Shortcut};
    let mut picker = screen();
    assert_eq!(picker.shortcut(21, false), Shortcut::Ignore);
    assert_eq!(picker.shortcut(21, true), Shortcut::Reload);
    picker.shortcut(61, false);
    for code in [21, 43, 62, 63, 64, 65] {
        assert_eq!(picker.shortcut(code, true), Shortcut::Ignore);
    }
    assert_eq!(picker.shortcut(42, true), Shortcut::Backspace);
    picker.shortcut(61, false);
    assert_eq!(picker.shortcut(65, false), Shortcut::Dance);
}

#[test]
fn cover_priority_and_background_animation_match_the_texture_thresholds() {
    use performous::browser::{background, cover_art, types::CoverArt};
    let mut chart = empty_chart(0);
    assert_eq!(cover_art(&chart), CoverArt::Singing);
    chart.band.add_header("Keyboard");
    assert_eq!(cover_art(&chart), CoverArt::Instrument);
    chart.band.add_header("Drums");
    assert_eq!(cover_art(&chart), CoverArt::Band);
    chart.dance = cached_dance();
    assert_eq!(cover_art(&chart), CoverArt::Dance);
    chart.background.bytes = b"stage.png".to_vec();
    assert_eq!(cover_art(&chart), CoverArt::Background);
    chart.cover.bytes = b"album.png".to_vec();
    assert_eq!(cover_art(&chart), CoverArt::Cover);
    let tile = background(512.0, 1.8, 25.0);
    assert!(!tile.zoom);
    assert_eq!((tile.left, tile.right), (1.25, 6.25));
    assert!(!background(1024.0, 1.1, 0.0).zoom);
    let wide = background(513.0, 1.1001, std::f64::consts::FRAC_PI_2);
    assert!(wide.zoom);
    assert_eq!(wide.scale, 1.3);
}

#[test]
fn search_survives_reentry_and_edits_one_unicode_scalar_at_a_time() {
    use performous::browser::{screen, types::Shortcut};
    let mut picker = screen();
    let mut browser = new_browser(0);
    picker.edit("Å曲👩‍🎤".as_bytes());
    picker.edit(&[0x80]);
    assert!(browser.set_filter(picker.search()));
    assert!(!browser.set_filter(picker.search()));
    picker.menu = 4;
    picker.jukebox = true;
    picker.enter(Default::default());
    assert_eq!(picker.menu(), 1);
    assert!(!picker.jukebox());
    assert_eq!(picker.shortcut(42, false), Shortcut::Backspace);
    assert_eq!(picker.search(), "Å曲👩‍");
    assert_eq!(browser.filter(), "Å曲👩‍🎤");
    assert!(browser.set_filter(""));
    assert_eq!(picker.search(), "Å曲👩‍");
}

#[test]
fn translated_prompts_keep_spacing_and_search_filter_sort_precedence() {
    use performous::browser::{screen, types::Labels};
    let mut picker = screen();
    let mut labels = Labels {
        no_search: "search".into(),
        no_filter: "filter".into(),
        no_songs: "empty".into(),
        website: "download".into(),
        search: "zoek".into(),
        songs: "liedjes".into(),
        options: "opties".into(),
        sort: "sort: ".into(),
        filter: "type: ".into(),
        scores: "scores".into(),
        jukebox: "jukebox".into(),
        start: "start".into(),
        open: "open".into(),
        ..Default::default()
    };
    labels.orders[2] = "artist".into();
    labels.kinds[1] = "dance".into();
    picker.enter(labels);
    assert_eq!(
        picker.prompt(false, 0, 0, true),
        "zoek   ↔ liedjes    ↕ opties"
    );
    assert_eq!(picker.prompt(false, 0, 2, true), "artist");
    assert_eq!(picker.prompt(false, 1, 2, true), "dance");
    picker.menu = 0;
    assert_eq!(picker.prompt(false, 1, 2, true), "↵ start");
    assert_eq!(picker.prompt(false, 1, 2, false), "↵ open");
    picker.menu = 2;
    assert_eq!(picker.prompt(false, 1, 2, false), "↔ sort:  artist");
    picker.menu = 3;
    assert_eq!(picker.prompt(false, 1, 2, false), "↔ type:  dance");
    picker.menu = 4;
    assert_eq!(picker.prompt(false, 1, 2, false), "↔ scores   ↵ jukebox");
    assert_eq!(picker.prompt(true, 0, 2, false), "download");
    assert_eq!(picker.empty_message(0), "empty");
    assert_eq!(picker.prompt(true, 1, 2, false), "dance");
    assert_eq!(picker.empty_message(1), "filter");
    picker.edit(b"title");
    assert_eq!(picker.prompt(true, 1, 2, false), "title");
    assert_eq!(picker.empty_message(1), "search");
    picker.close_menu();
    assert_eq!(picker.prompt(false, 1, 2, false), "title");
}

#[test]
#[cfg(unix)]
fn path_order_compares_roots_components_and_trailing_separators() {
    // Includes non-UTF-8 bytes and aliases for the same path. A dot
    // component compares literally, as in std::filesystem::path::compare.
    let paths: [&[u8]; 17] = [
        b"/a", b"b", b"a.", b"a/x", b"a///", b"a", b"//", b"/", b"a/", b"./a", b"a/.", b"//a",
        b"a/\xff", b"", b"/aa", b"a//x", b"a!",
    ];
    let mut keys: Vec<_> = paths
        .iter()
        .enumerate()
        .map(|(index, text)| Key {
            index,
            selected: index == 15,
            number: 0,
            text,
        })
        .collect();
    let mut browser = new_browser(Order::Path as u16);
    browser.arrange(&mut keys, false);
    let mut expected = [13, 9, 5, 4, 8, 10, 3, 15, 12, 16, 2, 1, 6, 7, 0, 11, 14];
    assert_eq!(browser.visible(), expected);
    assert_eq!(browser.target(), 7);
    browser.arrange(&mut keys, true);
    expected.reverse();
    assert_eq!(browser.visible(), expected);
    assert_eq!(browser.target(), 9);
}

#[test]
fn shared_artist_prefixes_follow_stable_full_key_order_in_both_directions() {
    let names: Vec<_> = (0..1024)
        .map(|i| format!("Group {:02}__Song {}", i % 11, (i * 13) % 17))
        .collect();
    let mut expected: Vec<_> = (0..names.len()).collect();
    expected.sort_by_key(|&i| &names[i]);
    let mut browser = new_browser(2);
    for descending in [false, true] {
        let mut keys: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(index, name)| Key {
                index,
                selected: index == 155,
                number: 0,
                text: name.as_bytes(),
            })
            .collect();
        if descending {
            expected.reverse();
        }
        browser.arrange(&mut keys, descending);
        assert_eq!(browser.visible(), expected);
        assert_eq!(browser.visible()[browser.target()], 155);
    }
}

#[test]
fn playlist_popup_clamps_both_axes_and_keeps_browser_shortcuts() {
    use performous::browser::{
        screen,
        types::{Action, Context, Labels},
    };
    let mut picker = screen();
    let ctx = Context::default();
    for (index, action) in [
        Action::PlayQueue,
        Action::Shuffle,
        Action::ViewQueue,
        Action::ClearQueue,
        Action::Back,
    ]
    .into_iter()
    .enumerate()
    {
        picker.enter(Labels {
            playlist: ["Play", "Shuffle", "View", "Clear", "Back"].map(String::from),
            ..Default::default()
        });
        picker.handle(NavButton::None, NavMenu::BNext, ctx);
        picker.handle(NavButton::Start, NavMenu::None, ctx);
        for _ in 0..7 {
            picker.handle(NavButton::None, NavMenu::ANext, ctx);
        }
        assert_eq!(picker.playlist_titles()[picker.popup_index()], "Back");
        for _ in index..4 {
            picker.handle(NavButton::None, NavMenu::BPrev, ctx);
        }
        assert_eq!(
            picker.handle(NavButton::End, NavMenu::None, ctx).action,
            Action::Select
        );
        assert!(picker.popup_open());
        assert_eq!(picker.popup_index(), index);
        let selected = picker.handle(NavButton::Start, NavMenu::None, ctx);
        assert_eq!((selected.action, selected.amount), (action, index as i32));
        assert!(!picker.popup_open());
        assert_eq!(picker.menu, u32::from(action != Action::ViewQueue));
    }
}

#[test]
fn artwork_slots_are_shared_by_native_path_and_reset_per_screen() {
    let mut art = performous::browser::artwork();
    assert_eq!(art.slot(b"songs/album.jpg").unwrap(), 0);
    assert_eq!(art.slot("songs/夜.jpg".as_bytes()).unwrap(), 1);
    assert_eq!(art.slot(b"songs//album.jpg").unwrap(), 0);
    assert_eq!(art.slot(b"songs/ALBUM.jpg").unwrap(), 2);
    #[cfg(unix)]
    assert_eq!(art.slot(b"songs/\xff.jpg").unwrap(), 3);
    #[cfg(windows)]
    assert_eq!(art.slot(br"songs\album.jpg").unwrap(), 0);
    art.clear();
    assert_eq!(art.slot("songs/夜.jpg".as_bytes()).unwrap(), 0);
}

#[test]
fn cached_drum_subtracks_are_excluded_from_guitar_search() {
    let mut chart = empty_chart(0);
    chart.band = performous::guitar::cached_band(false, true, false);
    let mut browser = new_browser(0);
    for _ in 0..4 {
        browser.change_kind(1);
    }
    assert!(!browser.accepts(&chart));
    let icons = performous::browser::icons(&chart, 0.4, 0.1);
    assert_eq!(icons.count, 1);
    assert_eq!(icons.entries[0].sprite, 4);
}

#[test]
fn accented_names_sort_with_their_base_letter() {
    let names = ["Z", "Á", "P", "B", "A", "Ö", "O"];
    for mode in [
        Order::Title,
        Order::Artist,
        Order::Creator,
        Order::Genre,
        Order::Edition,
        Order::Language,
    ] {
        let mut browser = new_browser(mode as u16);
        let mut keys: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(index, text)| Key {
                index,
                selected: index == 1,
                number: 0,
                text: text.as_bytes(),
            })
            .collect();
        browser.arrange(&mut keys, false);
        assert_eq!(browser.visible(), [4, 1, 3, 6, 5, 2, 0]);
        assert_eq!(browser.target(), 1);
    }
}
