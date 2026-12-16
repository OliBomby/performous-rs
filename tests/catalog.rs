use performous_core::catalog::new_catalog;
use performous_core::library::Song;

#[test]
fn matching_keeps_byte_lengths_and_ascending_ids() {
    let mut songs = new_catalog();
    for (id, artist) in [(9, "Ĳ"), (30, "The"), (3, "aa"), (7, "AZ")] {
        assert_eq!(
            songs.insert(artist.into(), "X".into(), false, true, id),
            Ok(id)
        );
    }
    assert_eq!(songs.candidates(2, 1), &[2, 3, 0]);
    assert_eq!(songs.ordered(), &[2, 3, 0, 1]);
    assert!(songs.find(99).is_empty());
    assert_eq!(songs.find(30)[0].artist, "The");
    assert!(!songs.attach(7, Song::default()));
    assert!(songs.identify(&Song::default()).is_err());
}

#[test]
fn exhausted_id_range_never_overwrites_an_existing_song() {
    let mut songs = new_catalog();
    let mut add = |requested| songs.insert("a".into(), "b".into(), false, true, requested);
    assert_eq!(add(0), Ok(0));
    assert_eq!(add(u32::MAX), Ok(u32::MAX));
    assert_eq!(add(0), Ok(1));
    assert_eq!(songs.records().len(), 3);
}

#[test]
fn database_song_ids_and_flags_survive_without_a_live_chart() {
    let mut songs = new_catalog();
    songs
        .insert("First".into(), "One".into(), true, true, 12)
        .unwrap();
    songs
        .insert("Second".into(), "Two".into(), false, true, 4)
        .unwrap();
    songs.set_broken(&Song::default(), false);
    let rows = songs.saved_songs();
    assert_eq!(rows[0].id, 4);
    assert_eq!(rows[1].id, 12);
    assert!(rows[1].broken);
    assert!(!rows[0].broken);
}
