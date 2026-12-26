//! Text song charts. The host supplies UTF-8 after charset detection.
mod dance;
pub use dance::{cached_dance, dance_tracks};
mod finalize;
pub use finalize::together;
pub(crate) mod parts;
pub use parts::{vocal_part, vocal_parts};
mod metadata;
mod singstar;
mod xml;
pub use crate::xml::xml_encoding;
pub use metadata::{ini_header, stepmania, txt_header};
pub(crate) use xml::xml_score;
pub use xml::{xml_header, xml_notes};
mod timeline;
pub use timeline::{Seek, timeline};
mod source;
pub use source::{ReadError, format, read_chart};
mod ultrastar;
use regex::Regex;
pub use singstar::singstar;
use std::sync::LazyLock;
pub use ultrastar::ultrastar;

pub mod types {
    use std::collections::BTreeMap;

    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Format {
        Unknown,
        Xml,
        Sm,
        Txt,
        Ini,
    }
    /// The fields kept by a live song and copied to the library cache.
    #[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
    pub struct SongInfo {
        pub title: String,
        pub artist: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub edition: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub tags: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub version: String,
        pub year: i32,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub language: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub creator: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub provider: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub comment: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub genre: String,
        #[serde(deserialize_with = "crate::library::nullable_time")]
        pub start: f64,
        #[serde(deserialize_with = "crate::library::nullable_time")]
        pub end: f64,
        #[serde(deserialize_with = "crate::library::nullable_time")]
        pub video_gap: f64,
    }
    #[derive(Clone, Copy)]
    pub struct Stop {
        pub begin: f64,
        pub duration: f64,
    }
    #[derive(Copy, Clone)]
    pub struct Tempo {
        pub tick: f64,
        pub begin: f64,
        pub step: f64,
    }
    #[derive(Clone, Copy, Default)]
    pub struct Arrow {
        pub panel: u32,
        pub kind: u8,
        pub begin: f64,
        pub end: f64,
        pub phase: f64,
    }
    #[derive(Clone, Default)]
    pub struct DanceTracks {
        pub tracks: Vec<Steps>,
        pub stops: Vec<Stop>,
    }
    #[derive(Clone, Default)]
    pub struct Steps {
        pub mode: String,
        pub description: String,
        pub difficulty: u8,
        pub arrows: Vec<Arrow>,
    }
    #[derive(Debug, Copy, Clone, Default)]
    pub struct SungNote {
        pub begin: f64,
        pub end: f64,
        pub pitch: f32,
        pub previous: f32,
        pub kind: u8,
        pub text_end: usize,
    }
    #[derive(Default)]
    pub struct VocalLine {
        pub notes: Vec<SungNote>,
        pub text: String,
    }

    pub struct VocalPart {
        pub id: String,
        pub name: String,
        pub line: VocalLine,
        pub low: f32,
        pub high: f32,
        pub begin: f64,
        pub end: f64,
        pub factor: f64,
        pub tuning: f64,
    }

    pub struct VocalParts {
        pub tracks: Vec<VocalPart>,
        pub fallback: VocalPart,
    }

    pub struct Section {
        pub begin: f64,
        pub name: String,
    }

    pub struct Timeline {
        pub tempos: Vec<Tempo>,
        pub beats: Vec<f64>,
        pub sections: Vec<Section>,
        pub preview: f64,
    }

    // Intermediate data belongs to the parser. Only the resulting chart
    // needs to be visible to desktop consumers.
    pub struct Field {
        pub line: u32,
        pub key: String,
        pub value: String,
    }

    pub struct Metadata {
        pub title: String,
        pub artist: String,
        pub edition: String,
        pub genre: String,
        pub creator: String,
        pub language: String,
        pub provider: String,
        pub comment: String,
        pub tags: String,
        pub cover: String,
        pub background: String,
        pub video: String,
        pub audio: String,
        pub instrumental: String,
        pub vocals: String,
        /// Explicit UltraStar singer declarations, keyed by one-based player number.
        pub singers: BTreeMap<u32, String>,
        pub year: i32,
        pub start: f64,
        pub end: f64,
        pub video_gap: f64,
        pub preview_start: f64,
        pub bpm: f32,
        pub gap: f64,
        pub relative: bool,
        pub body: usize,
    }

    pub struct DanceChart {
        pub meta: Metadata,
        pub tempos: Vec<Tempo>,
        pub stops: Vec<Stop>,
        pub beats: Vec<f64>,
        pub tracks: Vec<Steps>,
    }

    #[derive(Clone, Default)]
    pub struct Syllable {
        pub kind: u8,
        pub begin: f64,
        pub end: f64,
        pub pitch: f32,
        pub previous: f32,
        pub text: String,
    }

    pub struct Voice {
        pub notes: Vec<Syllable>,
        pub low: f32,
        pub high: f32,
    }

    pub struct Correction {
        pub first: String,
        pub second: String,
        pub end: f64,
        pub length: f64,
        pub join: bool,
    }

    #[derive(Default)]
    pub struct Summary {
        pub begin: f64,
        pub end: f64,
        pub factor: f64,
        pub shift: f32,
        pub corrections: Vec<Correction>,
    }

    #[derive(Default)]
    pub struct Lyrics {
        pub voices: BTreeMap<u32, Voice>,
        pub duet: Voice,
        pub tempos: Vec<Tempo>,
        pub warnings: Vec<String>,
        pub short_notes: Vec<u32>,
        pub skipped_breaks: u32,
        pub overlaps: u32,
    }

    pub struct Singer {
        pub id: String,
        pub name: String,
    }

    #[derive(Default)]
    pub struct XmlHeader {
        pub title: String,
        pub artist: String,
        pub bpm: f32,
        pub singers: Vec<Singer>,
    }

    pub struct XmlNote {
        pub lyric: String,
        pub pitch: i32,
        pub duration: f64,
        pub freestyle: bool,
        pub bonus: bool,
    }

    pub struct Sentence {
        pub singer: String,
        pub has_singer: bool,
        pub section: String,
        pub has_section: bool,
        pub notes: Vec<XmlNote>,
    }

    pub struct Melody {
        pub voice: Voice,
        pub sections: Vec<Section>,
    }
}
use types::{Arrow, Field, Steps, Tempo};

fn song_section(line: &str) -> bool {
    let Some((header, tail)) = line.trim_ascii_start().split_at_checked(6) else {
        return false;
    };
    header.eq_ignore_ascii_case("[song]")
        && matches!(tail.trim_ascii_start().as_bytes().first(), None | Some(b';' | b'#'))
}

pub fn is_ini(input: &str) -> bool {
    input.lines().any(song_section)
}

fn strip_tags(value: &str) -> String {
    if !value.contains('<') {
        return value.to_owned();
    }
    static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i-u)<br */?>").unwrap());
    static STYLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"</?(?i-u:b|i|u|s|size|font|align|gradient|sub|sup|link)([= ][^>]*)?>",
            r"|<(?i-u:color)(=[^>]*)?>|</(?i-u:color)>"
        ))
        .unwrap()
    });
    let text = BREAK.replace_all(value, "\n");
    STYLE.replace_all(&text, "").trim_ascii().to_owned()
}

pub fn ini_fields(input: &str, line: &mut u32) -> Vec<Field> {
    let mut fields = Vec::new();
    // Also accept bare key/value fragments for callers parsing just the body.
    let mut in_song = !input.lines().any(|row| row.trim_ascii_start().starts_with('['));
    for raw in input.lines() {
        *line += 1;
        let s = raw.trim_ascii();
        if s.starts_with('[') {
            if in_song {
                return fields;
            }
            in_song = song_section(s);
            continue;
        }
        if !in_song {
            continue;
        }
        let Some((key, value)) = s.split_once('=') else {
            continue;
        };
        let key = key.trim_ascii_end();
        if key.is_empty()
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
            || value.contains('\r')
        {
            continue;
        }
        let value = strip_tags(value.trim_ascii_start());
        if !value.is_empty() {
            fields.push(Field {
                line: *line,
                key: key.to_ascii_lowercase(),
                value,
            });
        }
    }
    *line += 1;
    fields
}

fn seconds(tempos: &[Tempo], tick: f64) -> Result<f64, &'static str> {
    let t = tempos
        .iter()
        .rev()
        .find(|t| t.tick <= tick)
        .ok_or(if tempos.is_empty() {
            "BPM data missing"
        } else {
            "INTERNAL ERROR: BPM data invalid"
        })?;
    Ok(t.begin + (tick - t.tick) * t.step)
}

struct Lines<'a> {
    rows: std::str::SplitTerminator<'a, char>,
    line: &'a mut u32,
}

impl<'a> Lines<'a> {
    fn next(&mut self) -> Option<&'a str> {
        *self.line += 1;
        self.rows.next().map(str::trim_ascii)
    }

    fn field(&mut self) -> Result<&'a str, &'static str> {
        let row = self.next().ok_or("Required note data missing")?;
        Ok(row.split_once(':').map_or(row, |(s, _)| s.trim_ascii()))
    }

    fn arrows(&mut self, tempos: &[Tempo], last: &mut u32) -> Result<Vec<Arrow>, String> {
        let mut arrows: Vec<Arrow> = Vec::new();
        let mut holds: Vec<Option<usize>> = Vec::new();
        let mut pending = Vec::new();
        let mut measure = 1u32;
        let mut begin = 0.0;
        let mut rows = 0u32;
        while let Some(row) = self.next() {
            if row.is_empty() || row.starts_with("//") {
                continue;
            }
            if row.starts_with('#') {
                break;
            }
            if !row.starts_with([',', ';']) {
                let body = row.strip_suffix([',', ';']).unwrap_or(row);
                for (panel, byte) in body.bytes().enumerate() {
                    let kind = match byte {
                        b'0' => continue,
                        b'1'..=b'4' | b'M' | b'L' => byte,
                        c if c.is_ascii_alphabetic() => b'1',
                        c => return Err(format!("Invalid note command: {}", char::from(c))),
                    };
                    pending.push((rows, panel, kind));
                }
                rows += 1;
                if row == body {
                    continue;
                }
            }
            // The first measure starts at zero even when OFFSET is nonzero.
            let end = seconds(tempos, f64::from(measure) * 16.0)?;
            let step = (end - begin) / f64::from(rows.max(1));
            for (index, panel, kind) in pending.drain(..) {
                let time = begin + f64::from(index) * step;
                if holds.len() <= panel {
                    holds.resize(panel + 1, None);
                }
                let hold = &mut holds[panel];
                if kind == b'3' {
                    let idx = hold.take().ok_or("Hold end without beginning")?;
                    arrows[idx].end = time;
                } else {
                    *hold = matches!(kind, b'2' | b'4').then_some(arrows.len());
                    arrows.push(Arrow {
                        panel: panel as u32,
                        kind,
                        begin: time,
                        end: time,
                        phase: f64::from(index) / f64::from(rows),
                    });
                }
            }
            rows = 0;
            begin = end;
            measure += 1;
        }
        *last = (*last).max(measure.checked_mul(16).ok_or("Too many measures")?);
        Ok(arrows)
    }
}

pub fn steps(input: &str, tempos: &[Tempo], line: &mut u32, last: &mut u32) -> Result<Vec<Steps>, String> {
    let mut lines = Lines {
        rows: input.split_terminator('\n'),
        line,
    };
    let mut tracks = Vec::new();
    while let Some(first) = lines.next() {
        let mode = first
            .split_once(':')
            .map_or(first, |(s, _)| s.trim_ascii())
            .to_lowercase();
        let description = lines.field()?.to_owned();
        let difficulty = match lines.field()?.to_uppercase().as_str() {
            "BEGINNER" => 0,
            "EASY" => 1,
            "MEDIUM" => 2,
            "HARD" => 3,
            "CHALLENGE" => 4,
            _ => 5,
        };
        lines.field()?; // meter
        lines.field()?; // radar
        let arrows = lines.arrows(tempos, last)?;
        if matches!(
            mode.as_str(),
            "dance-single" | "dance-double" | "dance-solo" | "pump-single" | "ez2-single" | "ez2-real" | "para-single"
        ) {
            tracks.push(Steps {
                mode,
                description,
                difficulty,
                arrows,
            });
        }
    }
    Ok(tracks)
}

// A chart tick is a quarter of a beat.
fn seconds_per_tick(bpm: f32) -> Result<f64, &'static str> {
    let bpm = f64::from(bpm);
    if !(1.0..1e12).contains(&bpm) {
        return Err("Invalid BPM value");
    }
    Ok(15.0 / bpm)
}

fn tempo(map: &mut Vec<Tempo>, tick: f64, bpm: f32, gap: f64) -> Result<(), &'static str> {
    let step = seconds_per_tick(bpm)?;
    if map.last().is_some_and(|t| t.tick >= tick) {
        map.pop();
    }
    let begin = if map.is_empty() && tick == 0.0 {
        gap
    } else {
        seconds(map, tick)?
    };
    map.push(Tempo { tick, begin, step });
    Ok(())
}

pub fn initial_tempo(bpm: f32, gap: f64) -> Result<Tempo, &'static str> {
    Ok(Tempo {
        tick: 0.0,
        begin: gap,
        step: seconds_per_tick(bpm)?,
    })
}
