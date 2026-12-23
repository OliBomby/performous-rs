//! SingStar supports both shared sentences and per-track sentences. Only
//! elements in the root MELODY namespace participate in either variant.
use super::singstar;
use super::types::{Melody, Sentence, Singer, Tempo, XmlHeader, XmlNote};
use crate::number::{integer, number};
use roxmltree::Node;

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str, String> {
    node.attribute(name).ok_or_else(|| {
        format!(
            "Missing XML attribute {name} in element {}",
            node.tag_name().name()
        )
    })
}

fn elements<'a, 'input>(
    node: Node<'a, 'input>,
    tag: &'static str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    let ns = node.tag_name().namespace();
    node.children().filter(move |child| {
        child.is_element() && child.tag_name().namespace() == ns && child.tag_name().name() == tag
    })
}

pub fn xml_header(text: &str, together: &str) -> Result<XmlHeader, String> {
    let doc = crate::xml::parse(text, 100_000)?;
    let root = doc.root_element();
    let mut header = XmlHeader::default();
    if root.tag_name().name() != "MELODY" {
        return Err("Required header fields missing".into());
    }
    let parent = if root.children().any(|n| n.is_comment()) {
        root
    } else {
        doc.root()
    };
    for node in parent.children().filter(Node::is_comment) {
        let comment = node.text().unwrap_or_default().trim_ascii();
        if let Some(value) = comment.strip_prefix("Artist:") {
            header.artist = value.trim_ascii_start().replace("&amp;", "&");
        } else if let Some(value) = comment.strip_prefix("Title:") {
            header.title = value.trim_ascii_start().replace("&amp;", "&");
        }
    }
    if header.title.is_empty() || header.artist.is_empty() {
        return Err("Required header fields missing".into());
    }
    let resolution = attribute(root, "Resolution")?;
    header.bpm = number(attribute(root, "Tempo")?)?;
    match resolution {
        "Semiquaver" => (),
        "Demisemiquaver" => header.bpm *= 2.0,
        other => return Err(format!("Unknown tempo resolution: {other}")),
    }
    header.singers = singers(root, &header.artist, together)?;
    Ok(header)
}

fn singers(root: Node<'_, '_>, artist: &str, together: &str) -> Result<Vec<Singer>, String> {
    let mut singers = Vec::new();
    let mut artists = String::new();
    for node in elements(root, "TRACK") {
        let id = attribute(node, "Name")?;
        let name = if let Some(artist) = node.attribute("Artist") {
            if !artists.is_empty() {
                artists.push_str(" & ");
            }
            artists.push_str(artist);
            artist
        } else {
            id
        };
        singers.push(Singer {
            id: id.into(),
            name: name.into(),
        });
    }
    if singers.is_empty() {
        singers.push(Singer {
            id: "Player1".into(),
            name: artist.to_owned(),
        });
    } else if singers.len() > 1 {
        singers.push(Singer {
            id: super::parts::TOGETHER.into(),
            name: if artists.is_empty() {
                together.into()
            } else {
                artists
            },
        });
    }
    Ok(singers)
}

fn sentence(node: Node<'_, '_>) -> Result<Sentence, String> {
    let part = node.attribute("Part");
    let singer = node.attribute("Singer");
    let mut row = Sentence {
        section: part.unwrap_or_default().into(),
        has_section: part.is_some(),
        singer: singer.unwrap_or_default().into(),
        has_singer: singer.is_some(),
        notes: Vec::new(),
    };
    for note in elements(node, "NOTE") {
        row.notes.push(XmlNote {
            lyric: attribute(note, "Lyric")?.into(),
            pitch: integer(attribute(note, "MidiNote")?)?,
            duration: number(attribute(note, "Duration")?)?,
            freestyle: note.has_attribute("FreeStyle"),
            bonus: note.has_attribute("Bonus"),
        });
    }
    Ok(row)
}

pub fn xml_notes(text: &str, tempos: &[Tempo], voices: usize) -> Result<Vec<Melody>, String> {
    let doc = crate::xml::parse(text, 100_000)?;
    melodies(doc.root_element(), tempos, voices)
}

// Cached headers only retain the number of singers. Recover their identities
// from the same document used to read the notes.
pub(crate) fn xml_score(
    text: &str,
    tempos: &[Tempo],
    artist: &str,
    together: &str,
) -> Result<(Vec<Singer>, Vec<Melody>), String> {
    let doc = crate::xml::parse(text, 100_000)?;
    let root = doc.root_element();
    let singers = singers(root, artist, together)?;
    let tracks = melodies(root, tempos, singers.len())?;
    Ok((singers, tracks))
}

fn melodies(root: Node<'_, '_>, tempos: &[Tempo], voices: usize) -> Result<Vec<Melody>, String> {
    let has_sentences = |n: &Node<'_, '_>| elements(*n, "SENTENCE").next().is_some();
    let tracks: Vec<_> = if root.tag_name().name() != "MELODY" {
        Vec::new()
    } else if has_sentences(&root) {
        vec![root]
    } else {
        elements(root, "TRACK")
            .filter(has_sentences)
            .take(2)
            .collect()
    };
    if tracks.is_empty() {
        return Err("No valid tracks or sentences found".into());
    }
    if voices == 0 {
        return Err("SongParser-xml vocalIt past the end".into());
    }
    let players = voices.min(2);
    (0..players)
        .map(|player| {
            let rows = elements(tracks[player % tracks.len()], "SENTENCE")
                .map(sentence)
                .collect::<Result<_, _>>()?;
            singstar(rows, tempos, player as u32, players as u32).map_err(str::to_owned)
        })
        .collect()
}
