use performous::menu::{state, types::Style};

#[test]
fn submenu_selection_and_visibility_survive_back_and_clear() {
    let mut menu = state();
    menu.last(0);
    menu.step(1, 0);
    menu.enter(0);
    assert_eq!(menu.selected, 0);
    assert!(menu.parents.is_empty());
    assert!(menu.open);
    menu.select(2, 4);
    menu.enter(5);
    menu.step(9, 5);
    menu.enter(7);
    assert_eq!(menu.parents, [2, 1]);
    menu.last(7);
    menu.step(1, 7);
    menu.select(8, 7);
    assert_eq!(menu.selected, 6);
    menu.back();
    assert_eq!(menu.selected, 1);
    menu.step(-10, 5);
    menu.step(-1, 5);
    assert_eq!(menu.selected, 0);
    menu.back();
    assert_eq!(menu.selected, 2);
    menu.back();
    assert!(!menu.open);
    menu.reset();
    assert_eq!(menu.selected, 0);
    assert!(!menu.open);
}

#[test]
fn intro_configuration_reserves_value_line_and_scrolls() {
    let mut menu = state();
    menu.enter(5);
    menu.enter(12);
    menu.select(5, 12);
    let list = menu.layout(Style::Intro, 12, true, 1.75, 4.5);
    assert_eq!(list.alpha, 0.75);
    assert_eq!(list.count, 4);
    assert_eq!(list.rows[0].index, 4);
    assert!(list.rows[1].selected);
    assert_eq!(list.rows[2].index, 6);
    assert_eq!(list.rows[2].y, -0.1_f32 + 3.0 * 0.065);
    assert_eq!(list.highlight, (f64::from(-0.1_f32) + 0.5 * 0.065) as f32);
    assert_eq!(list.value_y, (-0.1_f64 + 1.5 * 0.065) as f32);
    menu.last(12);
    let list = menu.layout(Style::Intro, 12, true, 2.0, 11.0);
    assert_eq!(list.rows[0].index, 8);
    assert!(list.rows[3].selected);
    menu.last(5);
    let exact = menu.layout(Style::Intro, 5, true, 0.5, 4.0);
    assert_eq!(exact.rows[0].index, 0);
    assert_eq!(exact.alpha, 0.0);
    assert!(exact.rows[4].selected);
}

#[test]
fn playlist_selection_spacing_and_path_highlight_use_different_steps() {
    let mut menu = state();
    menu.last(20);
    let list = menu.layout(Style::Playlist, 20, false, 0.0, 19.0);
    assert_eq!(list.count, 7);
    assert_eq!(list.rows[0].index, 13);
    assert_eq!(list.rows[5].y, -0.15_f32 + 5.0 * 0.05);
    assert_eq!(list.rows[6].y, -0.15_f32 + 6.0 * 0.049);
    let paths = menu.layout(Style::Paths, 20, false, 0.0, 16.5);
    assert_eq!(paths.count, 13);
    assert_eq!(paths.rows[0].index, 7);
    assert_eq!(paths.rows[12].y, -0.15_f32 + 12.0 * 0.03);
    assert_eq!(
        paths.highlight,
        (f64::from(-0.15_f32) + 9.5 * f64::from(0.08_f32)) as f32
    );
}

#[test]
fn selection_is_always_visible_even_at_the_edges() {
    for style in [Style::Intro, Style::Playlist, Style::Paths] {
        let mut menu = state();
        for _ in 0..3 {
            for count in 0..=50 {
                for index in 0..count {
                    menu.select(index as u32, count);
                    let layout = menu.layout(style, count, true, 0.0, 0.0);
                    let rows = &layout.rows[..layout.count];
                    assert!(rows.iter().all(|row| row.index < count));
                    assert!(rows.iter().any(|row| row.selected && row.index == index));
                }
            }
            menu.enter(50);
        }
    }
}

#[test]
fn overlay_uses_last_frames_width_and_advances_by_one_text_step() {
    let mut panel = performous::menu::overlay(2.0, 0.5, 3);
    assert_eq!(panel.height, 1.7);
    assert_eq!(panel.x, -0.575);
    assert_eq!(panel.y, -0.425);
    panel.measure(0.75);
    assert_eq!(panel.y, 0.0);
    panel.measure(0.5);
    assert_eq!(panel.next_width, 1.6);
    assert_eq!(panel.x, -0.575);
}
