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
    let first = songs(List::Library, &[song()]).unwrap();
    let data: serde_json::Value = serde_json::from_str(&first).unwrap();
    assert_eq!(
        data,
        serde_json::json!([{
            "Artist": "A & B", "Comment": song().comment, "Creator": "", "Edition": "",
            "HasError": false, "Language": "", "ProvidedBy": "", "Title": "L'été 🎤",
            "name": "A & B L'été 🎤"
        }])
    );
    let mut request = data[0].clone();
    assert_eq!(
        post("/api/add", request.to_string().as_bytes(), 0).status,
        400
    );
    request["RequestedBy"] = "Alice".into();
    let command = post("/api/add", request.to_string().as_bytes(), 0);
    assert_eq!(command.operation, Operation::Add);
    assert_eq!(command.song.title, song().title);
    assert_eq!(command.song.comment, song().comment);
    assert_eq!(
        command.song.unavailable(false),
        "Song \"A & B - L'été 🎤\" was not found."
    );
    let results = songs(List::Search, &[song()]).unwrap();
    assert!(!results.contains("\"name\""));
    assert!(!results.contains("\"Duration\""));
    let queue = songs(
        List::Playlist,
        &[
            song(),
            Song {
                duration: 0.000099,
                ..Song::default()
            },
            Song {
                duration: 45.0,
                ..Song::default()
            },
            Song {
                duration: f64::NAN,
                ..song()
            },
        ],
    )
    .unwrap();
    let rows: serde_json::Value = serde_json::from_str(&queue).unwrap();
    assert_eq!(rows[0]["Duration"], std::f64::consts::PI);
    assert_eq!(rows[1]["Duration"], 0.000099);
    assert_eq!(rows[2]["Duration"], 45.0);
    assert!(rows[3]["Duration"].is_null());
    assert!(rows[0].get("name").is_none());
    assert_eq!(songs(List::Playlist, &[]).unwrap(), "[]");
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
    ])
    .unwrap();
    assert_eq!(dict, r#"{"artist":"Künstler","view_playlist":"Liste"}"#);
}

#[test]
fn requests_require_names_and_enforce_the_browser_limit() {
    let request = |name: serde_json::Value| {
        let mut data = serde_json::to_value(song()).unwrap();
        data["RequestedBy"] = name;
        post("/api/add", data.to_string().as_bytes(), 0)
    };
    for name in ["  Ada  ", "🎤🎤", &"é".repeat(24)] {
        let cmd = request(name.into());
        assert_eq!(cmd.operation, Operation::Add);
        assert_eq!(cmd.song.requested_by.as_deref(), Some(name.trim()));
    }
    for invalid in [
        serde_json::Value::Null,
        "".into(),
        "  ".into(),
        serde_json::json!(42),
        "a".repeat(25).into(),
        "🎤".repeat(13).into(),
        "A\nB".into(),
        "A\u{2028}B".into(),
    ] {
        assert_eq!(request(invalid).status, 400);
    }
}
