use performous::web::{
    get, mime, post, songs, translations,
    types::{Get, List, Operation, Song, Translation},
};

fn song() -> Song {
    Song {
        title: "L'été 🎤".into(),
        artist: "A & B".into(),
        comment: "\n\t\u{001b}\"\\".into(),
        duration: std::f64::consts::PI,
        ..Song::default()
    }
}

#[test]
fn songs_have_distinct_library_search_and_playlist_shapes() {
    let first = songs(List::Library, vec![song()]);
    assert_eq!(
        first,
        r#"[{"Artist":"A & B","Comment":"\n\t\u001B\"\\","Creator":"","Edition":"","HasError":false,"Language":"","ProvidedBy":"","Title":"L'été 🎤","name":"A & B L'été 🎤"}]"#
    );
    let command = post("/api/add", &first.as_bytes()[1..first.len() - 1], 0);
    assert_eq!(command.operation, Operation::Add);
    assert_eq!(command.song.title, song().title);
    assert_eq!(command.song.comment, song().comment);
    assert_eq!(
        command.song.unavailable(false),
        "Song \"A & B - L'été 🎤\" was not found."
    );
    let results = songs(List::Search, vec![song()]);
    assert!(!results.contains("\"name\""));
    assert!(!results.contains("\"Duration\""));
    let queue = songs(
        List::Playlist,
        vec![
            song(),
            Song {
                duration: 0.000099,
                ..Song::default()
            },
            Song {
                duration: 45.0,
                ..Song::default()
            },
        ],
    );
    assert!(queue.contains("\"Duration\":3.1415926535897931,"));
    assert!(queue.contains("\"Duration\":9.8999999999999994e-05,"));
    assert!(queue.contains("\"Duration\":45,"));
    assert_eq!(songs(List::Playlist, Vec::new()), "[]");
}

#[test]
fn playlist_commands_require_in_range_integer_indices() {
    let move_song = |bytes: &[u8]| post("/api/setposition", bytes, 3);
    let command = move_song(br#"{"songId":2,"position":1}"#);
    assert_eq!(command.operation, Operation::Move);
    assert_eq!((command.index, command.position), (2, 1));
    for invalid in [
        "-1",
        "-0.1",
        "1.5",
        "1.0",
        "3",
        "4294967296",
        "18446744073709551616",
        "null",
        r#""0""#,
    ] {
        let source = format!(r#"{{"songId":{invalid},"position":0}}"#);
        let target = format!(r#"{{"songId":0,"position":{invalid}}}"#);
        for result in [
            post("/api/remove", source.as_bytes(), 3),
            move_song(source.as_bytes()),
            move_song(target.as_bytes()),
        ] {
            assert_eq!(result.status, 400, "{invalid}");
            assert_eq!(result.operation, Operation::Reply);
        }
    }
    assert_eq!(
        post("/api/remove", br#"{"songId":0}"#, 1).operation,
        Operation::Remove
    );
    assert_eq!(post("/api/remove", b"{}", 0).message, "Playlist is empty.");
}

#[test]
fn invalid_bodies_produce_replies_and_do_not_mutate_the_queue() {
    for bytes in [b"".as_slice(), b"null", b"{", b"[]", b"{}", &[0xff]] {
        for path in ["/api/add", "/api/search", "/api/remove", "/api/setposition"] {
            let cmd = post(path, bytes, 2);
            assert_eq!(cmd.operation, Operation::Reply);
            assert_eq!(cmd.status, 400);
        }
    }
    assert_eq!(post("/other", b"{}", 2).status, 404);
    assert_eq!(
        post("/api/search", r#"{"query":"夏"}"#.as_bytes(), 2).query,
        "夏"
    );
}

#[test]
fn routes_and_language_keys_preserve_case_and_sorted_output() {
    assert_eq!(get("/api/getDataBase.json"), Get::Library);
    assert_eq!(get("/api/getplaylistTimeout"), Get::Timeout);
    assert_eq!(get("/api/getPlaylistTimeout"), Get::File);
    assert_eq!(mime("/js/foo.js"), "text/javascript");
    assert_eq!(mime("/style.css"), "text/css");
    assert_eq!(mime("/img/header.png"), "");
    let dict = translations(vec![
        Translation {
            key: "view playlist".into(),
            text: "Liste".into(),
        },
        Translation {
            key: "artist".into(),
            text: "Künstler".into(),
        },
    ]);
    assert_eq!(dict, r#"{"artist":"Künstler","view_playlist":"Liste"}"#);
}
