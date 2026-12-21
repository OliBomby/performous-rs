//! Convert SingStar sentences to timed vocal tracks and sections.
use super::seconds;
use super::types::{Melody, Section, Sentence, Syllable, Tempo, Voice};

pub fn singstar(
    sentences: Vec<Sentence>,
    tempos: &[Tempo],
    player: u32,
    players: u32,
) -> Result<Melody, &'static str> {
    let mut voice = Voice::default();
    let mut sections = Vec::new();
    let mut tick = 0u32;
    let mut singer = String::from("Solo 1");
    for sentence in sentences {
        let start = seconds(tempos, f64::from(tick))?;
        if sentence.has_section {
            sections.push(Section {
                begin: start,
                name: sentence.section,
            });
        }
        if sentence.has_singer {
            singer = sentence.singer;
        }
        if voice.notes.last().is_some_and(|n| n.kind != b'-') {
            voice.notes.push(Syllable {
                kind: b'-',
                begin: start,
                end: start,
                ..Default::default()
            });
        }
        let skip = (player != 0 && singer == "Solo 1")
            || (players > 1 && player != 1 && singer == "Solo 2");
        for note in sentence.notes {
            if !(0.0..=f64::from(u32::MAX)).contains(&note.duration) {
                return Err("Invalid XML note duration");
            }
            // Rests and the other player's sentences still advance this track.
            let begin = seconds(tempos, f64::from(tick))?;
            tick = tick
                .checked_add(note.duration as u32)
                .ok_or("XML note timestamp overflow")?;
            if skip || note.pitch == 0 {
                continue;
            }
            let mut text = note.lyric;
            if text.ends_with(" -") {
                text.truncate(text.len() - 2);
            } else if text.ends_with('-') {
                text.pop();
                text.push('~');
            } else {
                text.push(' ');
            }
            let kind = if note.freestyle {
                b'F'
            } else if note.bonus {
                b'*'
            } else {
                b':'
            };
            let pitch = note.pitch as f32;
            voice.low = voice.low.min(pitch);
            voice.high = voice.high.max(pitch);
            voice.notes.push(Syllable {
                kind,
                begin,
                end: seconds(tempos, f64::from(tick))?,
                pitch,
                previous: pitch,
                text,
            });
        }
    }
    Ok(Melody { voice, sections })
}
