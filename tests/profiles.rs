use performous::profiles::new_profiles;

#[test]
fn filter_keeps_the_first_matching_name_or_returns_to_the_start() {
    let mut players = new_profiles();
    for (id, name) in [(4, "A"), (6, "B"), (5, "B")] {
        players.add(name.into(), String::new(), true, id);
    }
    assert!(players.dirty());
    players.apply_filter(&players.ordered());
    assert_eq!(players.advance(-1), 2);
    assert_eq!(players.at(-1)[0].id, 6);
    assert_eq!(players.apply_filter(&[0, 2, 1]), 1);
    assert_eq!(players.apply_filter(&[0, usize::MAX]), 0);
    assert_eq!(players.count(), 1);
    assert_eq!(players.at(isize::MIN)[0].id, 4);
    assert_eq!(players.advance(isize::MAX), 0);
    assert_eq!(players.apply_filter(&[]), 0);
    assert!(players.at(0).is_empty());
    assert!(!players.dirty());
}

#[test]
fn selection_uses_first_id_for_a_duplicate_name_and_wraps_avatar_positions() {
    let mut players = new_profiles();
    assert!(players.current_name().is_empty());
    assert!(players.selected_id().is_none());
    players.advance(-1);
    players.add("Bob".into(), String::new(), true, 4);
    players.add("Chris".into(), String::new(), true, 7);
    players.show_all();
    players.advance(-1);
    assert_eq!(players.current_name(), "Chris");
    players.add("Alice".into(), String::new(), true, 1);
    players.add("Bob".into(), "bob.png".into(), true, 7);
    assert_eq!(players.count(), 2);
    players.show_all();
    assert_eq!(players.current_name(), "Chris");
    assert_eq!(players.selection(), 2);
    assert_eq!(players.count(), 4);
    assert_eq!(players.named("Bob"), Some(4));
    assert_eq!(players.find(8)[0].name, "Bob");
    assert_eq!(players.at(-3)[0].id, 4);
    assert_eq!(players.at(8)[0].name, "Alice");
    players.resolve_picture(8, b"\xff/Image.png");
    players.advance(1);
    assert_eq!(players.selected_id(), Some(4));
    assert_eq!(players.picture(3), b"\xff/Image.png");
    assert!(players.picture(1).is_empty());
    assert_eq!(players.avatars().count, 4);
    players.advance(-1);
    players.advance(10);
    assert_eq!(players.current_name(), "Alice");
}

#[test]
fn new_players_get_distinct_ids_starting_at_zero() {
    let mut players = new_profiles();
    for name in ["First", "Second"] {
        players.add(name.into(), String::new(), false, 0);
    }
    players.show_all();
    assert_eq!(players.count(), 2);
    assert_eq!(players.find(0)[0].name, "First");
    assert_eq!(players.named("Second"), Some(1));
}

#[test]
fn picture_names_survive_saves() {
    use performous::database::{decode, types::Records};
    let mut players = new_profiles();
    players.add("A & B".into(), "profile.png".into(), true, 2);
    players.add("Summer 夏".into(), String::new(), true, 4);
    players.resolve_picture(2, b"/images/profile.png");
    let records = Records {
        players: players.saved_players(),
        ..Default::default()
    };
    let mut loaded = new_profiles();
    loaded.restore(decode(&records.xml().unwrap()).unwrap().players);
    loaded.show_all();
    assert_eq!(loaded.count(), 2);
    assert_eq!(loaded.current_name(), "A & B");
    assert_eq!(loaded.find(4)[0].name, "Summer 夏");
    assert_eq!(loaded.find(2)[0].picture, "profile.png");
    assert!(loaded.picture(0).is_empty());
}

#[test]
fn player_portrait_and_reflection_keep_the_image_aspect_ratio() {
    use performous::{
        profiles::avatars,
        textures::{layout, types::Anchor},
    };
    let mut image = layout(2.);
    let list = avatars(0., 4);
    for avatar in &list.items[..list.count] {
        avatar.place(&mut image);
        assert_eq!(image.x, avatar.x);
        assert_eq!(image.y, avatar.bottom);
        assert_eq!(image.vertical, Anchor::End);
        assert_eq!(image.width, avatar.size);
        assert_eq!(image.height, 0.5 * avatar.size);
        let uv = avatar.reflect(&mut image);
        assert_eq!(image.vertical, Anchor::Start);
        assert_eq!(image.y, avatar.top);
        assert_eq!((uv.left, uv.top, uv.right, uv.bottom), (0., 1., 1., 0.));
    }
}

#[test]
fn empty_picture_and_zero_player_id_survive_database_loading() {
    use performous::{database::decode, settings::Registry};
    let mut players = new_profiles();
    let rows =
        decode(r#"<performous><players><player name="Singer" id="0"><picture/></player></players></performous>"#)
            .unwrap();
    players.load(rows.players, &Registry::default()).unwrap();
    assert_eq!(players.current_name(), "Singer");
    assert!(players.picture(0).is_empty());
    assert_eq!(players.selected_id(), Some(0));
}
