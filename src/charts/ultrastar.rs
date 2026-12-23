//! UltraStar note rows, relative timing and two-player chart assembly.
use super::types::{Lyrics, Syllable, Voice};
use super::{seconds, tempo};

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
    previous_end: f64,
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

pub fn ultrastar(
    input: &str,
    line: &mut u32,
    bpm: f32,
    gap: f64,
    relative: bool,
) -> Result<Lyrics, String> {
    let mut track = Lyrics {
        lead: Voice::default(),
        second: Voice::default(),
        duet: Voice::default(),
        tempos: Vec::new(),
        warnings: Vec::new(),
        short_notes: Vec::new(),
        skipped_breaks: 0,
        overlaps: 0,
    };
    let mut singer = b'1';
    let mut state = Timing::default();
    if bpm != 0.0 {
        tempo(&mut track.tempos, 0.0, bpm, gap)?;
    }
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
                tempo(&mut track.tempos, f64::from(ts), value, gap)?;
                continue;
            }
            b'P' => {
                if relative {
                    return Err("Relative note timing not supported with multiple singers".into());
                }
                singer = rest
                    .bytes()
                    .take(2)
                    .find(|b| matches!(b, b'1'..=b'3'))
                    .ok_or_else(|| {
                        let reason = if row.len() < 3 {
                            "too short"
                        } else {
                            "malformed"
                        };
                        format!("Invalid player info line [{reason}]: {row}")
                    })?;
                state = Timing::default();
                track.tempos.clear();
                if bpm != 0.0 {
                    tempo(&mut track.tempos, 0.0, bpm, gap)?;
                }
                continue;
            }
            _ => {}
        }
        let (start, mut n) = note(kind, rest, &mut state, relative, &mut track, *line)?;
        let voice = if singer == b'2' {
            &mut track.second
        } else {
            &mut track.lead
        };
        if relative && voice.notes.is_empty() {
            state.shift = start;
        }
        state.tick = start;
        if n.begin < state.previous_end {
            let last = voice
                .notes
                .last()
                .ok_or("The first note has a negative timestamp")?;
            if last.begin > n.begin {
                track.warnings.push(format!(
                    "Skipped overlapping notes: {} and {}.",
                    last.text, n.text
                ));
                continue;
            }
        }
        let prior = std::mem::replace(&mut state.previous_end, n.end);
        if kind == b'-' {
            if voice.notes.last().is_none_or(|n| n.kind == b'-') {
                continue;
            }
            n.begin = prior;
            n.end = prior;
        } else if n.end > n.begin {
            voice.low = voice.low.min(n.pitch);
            voice.high = voice.high.max(n.pitch);
        }
        n.previous = n.pitch;
        if singer == b'3' {
            track.lead.notes.push(n.clone());
            track.second.notes.push(n);
        } else {
            voice.notes.push(n);
        }
    }
    track.lead.finish();
    track.second.finish();
    if !track.lead.notes.is_empty() && !track.second.notes.is_empty() {
        merge(&mut track)?;
    }
    Ok(track)
}

fn merge(track: &mut Lyrics) -> Result<(), &'static str> {
    let mut first = track.lead.notes.iter().peekable();
    let mut second = track.second.notes.iter().peekable();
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
    track.duet.low = track.lead.low.min(track.second.low);
    track.duet.high = track.lead.high.max(track.second.high);
    Ok(())
}
