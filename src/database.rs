//! The player, song and high-score sections of database.xml.
//! Rows retain their file order on input. The three stores supply their
//! individual sort orders on output.
use crate::number::{integer, numeric_prefix};
use crate::xml::escape;
pub use crate::xml::read_xml;
use roxmltree::Node;
use std::io::{self, Write};

pub mod types {
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Player {
        pub id: u32,
        pub has_id: bool,
        pub name: String,
        pub picture: String,
    }
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Song {
        pub id: u32,
        pub artist: String,
        pub title: String,
        /// Full native chart path. Empty for databases predating per-file IDs.
        pub filename: Vec<u8>,
        pub broken: bool,
        /// Signed correction to the chart's own timing, in milliseconds.
        pub gap_ms: i32,
    }
    #[derive(Debug, Default, PartialEq, Eq, Clone)]
    pub struct Score {
        pub player: u32,
        pub song: u32,
        pub track: String,
        pub level: u16,
        pub timestamp: i64,
        pub score: u32,
    }
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Records {
        pub players: Vec<Player>,
        pub songs: Vec<Song>,
        pub scores: Vec<Score>,
    }
}

use types::*;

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

fn chart_filename(song: Node<'_, '_>) -> Result<Vec<u8>, String> {
    let Some(hex) = song.attribute("pathhex") else {
        return Ok(song
            .attribute("path")
            .unwrap_or_default()
            .as_bytes()
            .to_vec());
    };
    if !hex.is_ascii() || hex.len() % 2 != 0 {
        return Err("Invalid chart path encoding".into());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| "Invalid chart path encoding".into())
        })
        .collect()
}

pub fn decode(text: &str) -> Result<Records, String> {
    let document = crate::xml::parse(text, u32::MAX)?;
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
            filename: chart_filename(song)?,
            broken: song.attribute("broken") == Some("true"),
            gap_ms: song.attribute("gap_ms").map_or(Ok(0), integer)?,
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
            if !s.filename.is_empty() {
                if let Ok(path) = std::str::from_utf8(&s.filename)
                    && !path
                        .contains(|c: char| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
                {
                    out.write_all(b"\" path=\"")?;
                    escape(out, path, true)?;
                } else {
                    // Unix filenames need not be representable as XML text.
                    out.write_all(b"\" pathhex=\"")?;
                    for byte in &s.filename {
                        write!(out, "{byte:02x}")?;
                    }
                }
            }
            if s.gap_ms != 0 {
                write!(out, "\" gap_ms=\"{}", s.gap_ms)?;
            }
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

    pub fn save(&self, filename: &std::path::Path) -> io::Result<()> {
        crate::output::replace_file(filename, |out| self.write(out))
    }
}
