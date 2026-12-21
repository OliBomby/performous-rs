//! The player, song and high-score sections of database.xml.
//! Rows retain their file order on input. The three stores supply their
//! individual sort orders on output.
use crate::number::{integer, numeric_prefix};
use crate::xml::escape;
pub use crate::xml::read_xml;
use roxmltree::{Document, Node, ParsingOptions};
use std::io::{self, Write};

#[allow(unsafe_code)]
#[cfg_attr(not(performous_bridge), performous_shared_types::data)]
#[cxx::bridge(namespace = "saved")]
pub mod ffi {
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Player {
        id: u32,
        has_id: bool,
        name: String,
        picture: String,
    }
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Song {
        id: u32,
        artist: String,
        title: String,
        broken: bool,
    }
    #[derive(Debug, Default, PartialEq, Eq, Clone)]
    struct Score {
        player: u32,
        song: u32,
        track: String,
        level: u16,
        timestamp: i64,
        score: u32,
    }
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Records {
        players: Vec<Player>,
        songs: Vec<Song>,
        scores: Vec<Score>,
    }
    #[cfg(feature = "native-tests")]
    extern "Rust" {
        fn decode(text: &str) -> Result<Records>;
        fn xml(self: &Records) -> Result<String>;
        fn save(self: &Records, filename: &[u8]) -> Result<()>;
    }
}

use ffi::*;

fn required<'a>(element: Node<'a, '_>, name: &str) -> Result<&'a str, String> {
    element
        .attribute(name)
        .ok_or_else(|| format!("Attribute {name} not found"))
}

fn unsigned(value: &str) -> Result<u32, String> {
    numeric_prefix(value, false)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("Invalid unsigned integer '{value}'"))
}

pub fn decode(text: &str) -> Result<Records, String> {
    let opts = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let document = Document::parse_with_options(text, opts).map_err(|e| e.to_string())?;
    let root = document.root_element();
    if !root.has_tag_name("performous") {
        return Err("Expected performous database".into());
    }
    let mut records = Records::default();
    let rows = |section: &'static str, tag: &'static str| {
        root.children()
            .filter(move |n| n.has_tag_name(section))
            .flat_map(|node| node.children())
            .filter(move |n| n.has_tag_name(tag))
    };
    for player in rows("players", "player") {
        let name = required(player, "name")?.into();
        // Old databases can contain a non-numeric player ID. The profile
        // store assigns a fresh ID when importing such a row.
        let id = integer(required(player, "id")?).ok();
        let picture = player
            .children()
            .find(|n| n.has_tag_name("picture"))
            .and_then(|node| node.children().find(Node::is_text))
            .and_then(|node| node.text())
            .unwrap_or_default()
            .into();
        records.players.push(Player {
            id: id.unwrap_or_default() as u32,
            has_id: id.is_some(),
            name,
            picture,
        });
    }
    for song in rows("songs", "song") {
        records.songs.push(Song {
            id: integer(required(song, "id")?)? as u32,
            artist: required(song, "artist")?.into(),
            title: required(song, "title")?.into(),
            broken: song.attribute("broken") == Some("true"),
        });
    }
    for score in rows("hiscores", "hiscore") {
        let value = score
            .children()
            .find(Node::is_text)
            .and_then(|n| n.text())
            .ok_or("Score not found")?;
        records.scores.push(Score {
            player: unsigned(required(score, "playerid")?)?,
            song: unsigned(required(score, "songid")?)?,
            track: score.attribute("track").unwrap_or("vocals").into(),
            level: unsigned(score.attribute("level").unwrap_or("0"))? as u16,
            timestamp: i64::from(unsigned(score.attribute("unixtime").unwrap_or("0"))?),
            score: unsigned(value)?,
        });
    }
    Ok(records)
}

fn section<T, W: Write>(
    out: &mut W,
    name: &str,
    rows: &[T],
    row: impl Fn(&mut W, &T) -> io::Result<()>,
) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(out, "  <{name}/>");
    }
    writeln!(out, "  <{name}>")?;
    for entry in rows {
        row(out, entry)?;
    }
    writeln!(out, "  </{name}>")
}

impl Records {
    fn write(&self, out: &mut impl Write) -> io::Result<()> {
        writeln!(
            out,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<performous>"
        )?;
        section(out, "players", &self.players, |out, p| {
            out.write_all(b"    <player name=\"")?;
            escape(out, &p.name, true)?;
            write!(out, "\" id=\"{}\"", p.id)?;
            if p.picture.is_empty() {
                return writeln!(out, "/>");
            }
            out.write_all(b">\n      <picture>")?;
            escape(out, &p.picture, false)?;
            writeln!(out, "</picture>\n    </player>")
        })?;
        section(out, "songs", &self.songs, |out, s| {
            write!(out, "    <song id=\"{}\" artist=\"", s.id)?;
            escape(out, &s.artist, true)?;
            out.write_all(b"\" title=\"")?;
            escape(out, &s.title, true)?;
            writeln!(out, "\" broken=\"{}\"/>", s.broken)
        })?;
        section(out, "hiscores", &self.scores, |out, s| {
            write!(
                out,
                "    <hiscore playerid=\"{}\" songid=\"{}\" track=\"",
                s.player, s.song
            )?;
            escape(out, &s.track, true)?;
            writeln!(
                out,
                "\" level=\"{}\" unixtime=\"{}\">{}</hiscore>",
                s.level, s.timestamp, s.score
            )
        })?;
        writeln!(out, "</performous>")
    }

    pub fn xml(&self) -> io::Result<String> {
        let mut bytes = Vec::new();
        self.write(&mut bytes)?;
        String::from_utf8(bytes).map_err(io::Error::other)
    }

    pub fn save(&self, filename: &[u8]) -> io::Result<()> {
        crate::output::replace_file(&crate::library::path(filename)?, |out| self.write(out))
    }
}
