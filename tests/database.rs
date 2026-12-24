use performous::database::{decode, read_xml, types::*};
use std::fs;

#[test]
fn database_roundtrip_preserves_libxml_escaping_and_whitespace() {
    let v = "a\tb\nc\rd\"z' < & > 夏";
    let db = Records {
        players: vec![Player {
            id: 3,
            has_id: true,
            name: v.into(),
            picture: v.into(),
        }],
        ..Records::default()
    };
    let expected = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<performous>\n  <players>\n",
        "    <player name=\"a&#9;b&#10;c&#13;d&quot;z' &lt; &amp; &gt; 夏\" id=\"3\">\n",
        "      <picture>a\tb\nc&#13;d\"z' &lt; &amp; &gt; 夏</picture>\n",
        "    </player>\n  </players>\n  <songs/>\n  <hiscores/>\n</performous>\n"
    );
    assert_eq!(db.xml().unwrap(), expected);
    assert_eq!(decode(expected).unwrap(), db);
}

#[test]
fn legacy_rows_keep_defaults_and_first_picture() {
    let text = r#"<performous>
      <players><player name="Foo" id="legacy"><picture>one</picture><picture>two</picture></player></players>
      <songs><song title="Summer" artist="Singer" id="2" broken="true"/></songs>
      <hiscores><hiscore songid="2" playerid="0">3456</hiscore></hiscores>
    </performous>"#;
    let db = decode(text).unwrap();
    assert_eq!(db.players[0].picture, "one");
    assert!(!db.players[0].has_id);
    assert!(db.songs[0].broken);
    assert!(db.songs[0].filename.is_empty());
    assert_eq!(
        db.scores[0],
        Score {
            player: 0,
            song: 2,
            level: 0,
            track: "vocals".into(),
            timestamp: 0,
            score: 3456
        }
    );
}

#[test]
fn invalid_xml_or_missing_mandatory_fields_are_rejected() {
    for text in [
        "<performous>",
        "<invalid/>",
        "<performous><players><player id='1'/></players></performous>",
        "<performous><songs><song artist='A' title='T'/></songs></performous>",
        "<performous><hiscores><hiscore playerid='0' songid='0'/></hiscores></performous>",
        "<performous><hiscores><hiscore playerid='0' songid='0'>oops</hiscore></hiscores></performous>",
    ] {
        assert!(decode(text).is_err(), "{text}");
    }
}

#[test]
fn failed_write_preserves_existing_database_and_removes_temporary_file() {
    let dir = std::env::temp_dir().join(format!("performous-db-{}", std::process::id()));
    let file = dir.join("歌.xml");
    let path = file.as_path();
    let mut records = Records::default();
    records.save(path).unwrap();
    records.songs.push(Song {
        id: 7,
        artist: "A & B".into(),
        title: "One".into(),
        filename: b"chart/song.ini".to_vec(),
        broken: true,
        gap_ms: 50,
    });
    records.scores.push(Score {
        song: 7,
        player: 4,
        track: "Guitar".into(),
        timestamp: 12345,
        score: 4000,
        level: 2,
    });
    records.save(path).unwrap();
    let bytes = read_xml(path).unwrap();
    assert_eq!(
        decode(std::str::from_utf8(&bytes).unwrap()).unwrap(),
        records
    );
    records.songs[0].title.push('\0');
    assert!(records.save(path).is_err());
    assert_eq!(read_xml(path).unwrap(), bytes);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn live_stores_move_legacy_profiles_and_scores_into_the_saved_order() {
    use performous::database::types::{Player, Score};
    use performous::{profiles::new_profiles, scores::History};
    let mut profiles = new_profiles();
    profiles.add("Existing".into(), "".into(), true, 1);
    let admitted = profiles.restore(vec![
        Player {
            id: 5,
            has_id: true,
            name: "雪".into(),
            picture: "雪.png".into(),
        },
        Player {
            id: 5,
            has_id: true,
            name: "Duplicate".into(),
            picture: "".into(),
        },
        Player {
            name: "No ID".into(),
            ..Player::default()
        },
    ]);
    assert_eq!(admitted.len(), 3);
    assert_eq!(admitted[0].picture, "雪.png");
    let rows = profiles.saved_players();
    assert_eq!(rows.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 5, 6, 7]);
    assert!(rows.iter().all(|p| p.has_id));
    let mut scores = History::default();
    let row = |player, score| Score {
        player,
        score,
        track: "歌".into(),
        ..Score::default()
    };
    scores
        .restore(vec![row(5, 3500), row(7, 1999), row(1, 5000), row(6, 5000)])
        .unwrap();
    assert_eq!(
        scores.saved_scores(),
        [row(1, 5000), row(6, 5000), row(5, 3500), row(7, 1999)]
    );
    assert!(scores.restore(vec![Score::default()]).is_err());
}

#[test]
fn song_gap_corrections_are_signed_and_optional() {
    let text = r#"<performous><songs>
        <song id="1" artist="A" title="B" gap_ms="-120"/>
        <song id="2" artist="A" title="B" gap_ms="0"/>
        <song id="3" artist="A" title="B"/>
        </songs></performous>"#;
    let xml = decode(text).unwrap().xml().unwrap();
    assert!(xml.contains(r#"gap_ms="-120""#));
    assert_eq!(xml.matches("gap_ms=").count(), 1);
}
