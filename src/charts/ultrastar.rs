//! UltraStar note rows, relative timing and singer assignment.
use super::types::{Lyrics, Metadata, Syllable, Voice};
use super::{initial_tempo, seconds, tempo};

const LAST_TICK: u32 = 262_144;
const MAX_LENGTH: u32 = 2048;

impl Default for Voice {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            low: f32::MAX,
            high: f32::MIN_POSITIVE,
        }
    }
}

impl Voice {
    fn finish(&mut self) {
        if self
            .notes
            .last()
            .is_some_and(|n| n.kind != b'-' && n.begin == n.end)
        {
            self.notes.pop();
        }
    }
}

#[derive(Default)]
struct Timing {
    tick: u32,
    shift: u32,
}

fn tick(text: &str) -> Option<u32> {
    text.parse::<i32>().ok()?.try_into().ok()
}

fn word<'a>(input: &mut &'a str) -> &'a str {
    let s = input.trim_ascii_start();
    let (word, rest) = s.split_at(s.find(|c: char| c.is_ascii_whitespace()).unwrap_or(s.len()));
    *input = rest;
    word
}

fn note(
    kind: u8,
    mut input: &str,
    state: &mut Timing,
    relative: bool,
    track: &mut Lyrics,
    line: u32,
) -> Result<(u32, Syllable), &'static str> {
    let mut n = Syllable {
        kind,
        ..Default::default()
    };
    let (start, end) = match kind {
        b':' | b'R' | b'F' | b'*' | b'G' => {
            const INVALID: &str = "Invalid note line format";
            let start = tick(word(&mut input))
                .filter(|&t| t <= LAST_TICK)
                .ok_or(INVALID)?;
            let length = tick(word(&mut input))
                .filter(|&t| t <= MAX_LENGTH)
                .ok_or(INVALID)?;
            n.pitch = word(&mut input)
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or(INVALID)?;
            if length == 0 {
                track.short_notes.push(line);
            }
            if let Some(text) = input.strip_prefix(' ') {
                n.text = text.to_owned();
            }
            let start = start.checked_add(state.shift).ok_or(INVALID)?;
            (start, start.checked_add(length.max(1)).ok_or(INVALID)?)
        }
        b'-' => {
            let start = tick(word(&mut input)).unwrap_or(state.tick);
            let end = tick(word(&mut input)).unwrap_or(start);
            let start = start
                .checked_add(state.shift)
                .ok_or("Invalid sleep timestamp")?;
            let end = end
                .checked_add(state.shift)
                .ok_or("Invalid sleep timestamp")?;
            if relative {
                state.shift = end;
            }
            (start, end)
        }
        _ => return Err("Unknown note type"),
    };
    n.end = seconds(&track.tempos, f64::from(end))?;
    n.begin = seconds(&track.tempos, f64::from(start))?;
    Ok((start, n))
}

pub(super) fn player_number(text: &str) -> Option<u32> {
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|&n| n != 0)
}

// A declared P3 means singer three. Without a declaration the same
// marker is a bitmask selecting singers one and two.
fn select_players(row: &str, meta: &Metadata, players: &mut Vec<u32>) -> Result<(), String> {
    if meta.relative {
        return Err("Relative note timing not supported with multiple singers".into());
    }
    let marker = row.split_once(':').map_or(row, |(id, _)| id);
    let Some(number) = marker
        .strip_prefix('P')
        .and_then(|id| player_number(id.trim_ascii()))
    else {
        let reason = if row.len() < 3 {
            "too short"
        } else {
            "malformed"
        };
        return Err(format!("Invalid player info line [{reason}]: {row}"));
    };
    players.clear();
    if meta.singers.contains_key(&number) {
        players.push(number);
    } else {
        for bit in 0..u32::BITS {
            if number & (1 << bit) != 0 {
                players.push(bit + 1);
            }
        }
    }
    Ok(())
}

impl Lyrics {
    fn push_note(&mut self, player: u32, mut note: Syllable) -> Result<(), &'static str> {
        let voice = self.voices.entry(player).or_default();
        let last = voice.notes.last();
        if note.kind == b'-' {
            // A shared break can follow a different syllable in each voice.
            let Some(last) = last.filter(|n| n.kind != b'-') else {
                return Ok(());
            };
            note.begin = last.end;
            note.end = last.end;
        } else if let Some(last) = last.filter(|last| last.begin > note.begin) {
            self.warnings.push(format!(
                "Skipped overlapping notes: {} and {}.",
                last.text, note.text
            ));
            return Ok(());
        } else if last.is_none() && note.begin < 0.0 {
            return Err("The first note has a negative timestamp");
        } else if note.end > note.begin {
            voice.low = voice.low.min(note.pitch);
            voice.high = voice.high.max(note.pitch);
        }
        voice.notes.push(note);
        Ok(())
    }
}

pub fn ultrastar(input: &str, line: &mut u32, meta: &Metadata) -> Result<Lyrics, String> {
    let initial = if meta.bpm == 0.0 {
        None
    } else {
        Some(initial_tempo(meta.bpm, meta.gap)?)
    };
    let mut track = Lyrics::default();
    let mut players = vec![1];
    let mut state = Timing::default();
    track.tempos.extend(initial);
    for (index, row) in input.split_terminator('\n').enumerate() {
        if index > 0 {
            *line += 1;
        }
        let row = row.trim_end_matches('\r');
        if row.is_empty() {
            continue;
        }
        let Some(mut rest) = row.get(1..) else {
            return Err("Unknown note type".into());
        };
        let kind = row.as_bytes()[0];
        match kind {
            b'E' => break,
            b'#' => return Err("Key found in the middle of notes".into()),
            b'B' => {
                const INVALID: &str = "Invalid BPM line format";
                let ts = tick(word(&mut rest))
                    .filter(|&t| t <= LAST_TICK)
                    .ok_or(INVALID)?;
                let value = word(&mut rest).parse().map_err(|_| INVALID)?;
                tempo(&mut track.tempos, f64::from(ts), value, meta.gap)?;
                continue;
            }
            b'P' => {
                select_players(row, meta, &mut players)?;
                // A new part starts with the header tempo, even if a BPM
                // change replaced the first entry of the previous part.
                state = Timing::default();
                track.tempos.clear();
                track.tempos.extend(initial);
                continue;
            }
            _ => {}
        }
        let (start, mut n) = note(kind, rest, &mut state, meta.relative, &mut track, *line)?;
        if meta.relative
            && track
                .voices
                .get(&1)
                .is_none_or(|voice| voice.notes.is_empty())
        {
            state.shift = start;
        }
        state.tick = start;
        n.previous = n.pitch;
        let (&last, others) = players.split_last().expect("player numbers are nonzero");
        for &player in others {
            track.push_note(player, n.clone())?;
        }
        track.push_note(last, n)?;
    }
    track.voices.retain(|_, voice| {
        voice.finish();
        !voice.notes.is_empty()
    });
    if track.voices.len() == 2 && track.voices.contains_key(&1) && track.voices.contains_key(&2) {
        merge(&mut track)?;
    }
    Ok(track)
}

fn merge(track: &mut Lyrics) -> Result<(), &'static str> {
    let mut first = track.voices[&1].notes.iter().peekable();
    let mut second = track.voices[&2].notes.iter().peekable();
    let merged = &mut track.duet.notes;
    loop {
        // Stable merge. At equal times breaks precede syllables.
        let take_second = match (first.peek(), second.peek()) {
            (Some(a), Some(b)) => {
                b.begin < a.begin || (b.begin == a.begin && b.kind == b'-' && a.kind != b'-')
            }
            (None, _) => true,
            _ => false,
        };
        let Some(n) = (if take_second {
            second.next()
        } else {
            first.next()
        }) else {
            break;
        };
        if n.kind == b'-' {
            if merged.len() >= 2 && merged[merged.len() - 2].kind == b'-' {
                track.skipped_breaks += 1;
                continue;
            }
        } else if let Some(last) = merged.last_mut()
            && last.kind != b'-'
            && last.end > n.begin
        {
            // P3 supplies the same note to both singers. Keep it once before
            // overlap repair can shorten the first copy and insert a break.
            if last.begin == n.begin
                && last.end == n.end
                && last.kind == n.kind
                && last.pitch == n.pitch
            {
                continue;
            }
            track.overlaps += 1;
            let bpm = track
                .tempos
                .iter()
                .rev()
                .find(|t| t.begin <= last.begin)
                .ok_or("No BPM definition prior to this note...")?;
            // Only leave the usual two-tick gap if the note still fits.
            let gap = n.begin - 2.0 * bpm.step;
            let end = if gap > last.begin { gap } else { n.begin };
            last.end = end;
            merged.push(Syllable {
                kind: b'-',
                begin: end,
                end,
                ..Default::default()
            });
        }
        merged.push(n.clone());
    }
    merged.dedup_by(|a, b| a.kind == b'-' && b.kind == b'-');
    track.duet.low = track.voices[&1].low.min(track.voices[&2].low);
    track.duet.high = track.voices[&1].high.max(track.voices[&2].high);
    Ok(())
}
