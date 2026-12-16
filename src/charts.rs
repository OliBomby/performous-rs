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
pub use xml::{xml_header, xml_notes};
mod timeline;
pub use timeline::{Seek, timeline};
mod source;
pub(crate) use source::OPEN_ERROR;
pub use source::{format, read_chart};
mod ultrastar;
use regex::Regex;
pub use singstar::singstar;
use std::sync::LazyLock;
pub use ultrastar::ultrastar;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "charts")]
pub mod ffi {
    #[derive(Debug, PartialEq, Eq)]
    enum Format {
        Unknown,
        Xml,
        Sm,
        Txt,
        Ini,
    }

    struct Field {
        line: u32,
        key: String,
        value: String,
    }

    /// The fields kept by a live song and copied to the library cache.
    #[derive(Debug, Default, Clone)]
    struct SongInfo {
        title: String,
        artist: String,
        edition: String,
        tags: String,
        version: String,
        year: i32,
        language: String,
        creator: String,
        provider: String,
        comment: String,
        genre: String,
        start: f64,
        end: f64,
        video_gap: f64,
    }

    struct Metadata {
        title: String,
        artist: String,
        edition: String,
        genre: String,
        creator: String,
        language: String,
        provider: String,
        comment: String,
        tags: String,
        cover: String,
        background: String,
        video: String,
        audio: String,
        instrumental: String,
        vocals: String,
        first: String,
        second: String,
        year: i32,
        start: f64,
        end: f64,
        video_gap: f64,
        preview_start: f64,
        bpm: f32,
        gap: f64,
        relative: bool,
        body: usize,
    }

    #[derive(Clone, Copy)]
    struct Stop {
        begin: f64,
        duration: f64,
    }

    struct DanceChart {
        meta: Metadata,
        tempos: Vec<Tempo>,
        stops: Vec<Stop>,
        beats: Vec<f64>,
        tracks: Vec<Steps>,
    }

    #[derive(Copy, Clone)]
    struct Tempo {
        tick: f64,
        begin: f64,
        step: f64,
    }

    #[derive(Clone, Copy, Default)]
    struct Arrow {
        panel: u32,
        kind: u8,
        begin: f64,
        end: f64,
        phase: f64,
    }

    #[derive(Clone, Default)]
    struct DanceTracks {
        tracks: Vec<Steps>,
        stops: Vec<Stop>,
    }

    #[derive(Clone, Default)]
    struct Steps {
        mode: String,
        description: String,
        difficulty: u8,
        arrows: Vec<Arrow>,
    }

    #[derive(Clone, Default)]
    struct Syllable {
        kind: u8,
        begin: f64,
        end: f64,
        pitch: f32,
        previous: f32,
        text: String,
    }

    #[derive(Debug, Copy, Clone, Default)]
    struct SungNote {
        begin: f64,
        end: f64,
        pitch: f32,
        previous: f32,
        kind: u8,
        text_end: usize,
    }

    #[derive(Default)]
    struct VocalLine {
        notes: Vec<SungNote>,
        text: String,
    }

    extern "C++" {
        include!("performous-core/src/vocals.rs.h");
        #[namespace = "vocals"]
        type Highlights = crate::vocals::ffi::Highlights;
    }

    struct VocalPart {
        id: String,
        name: String,
        line: VocalLine,
        highlights: Highlights,
        low: f32,
        high: f32,
        begin: f64,
        end: f64,
        factor: f64,
        tuning: f64,
    }

    struct VocalParts {
        tracks: Vec<VocalPart>,
        fallback: VocalPart,
    }

    struct Voice {
        notes: Vec<Syllable>,
        low: f32,
        high: f32,
    }

    struct Correction {
        first: String,
        second: String,
        end: f64,
        length: f64,
        join: bool,
    }

    #[derive(Default)]
    struct Summary {
        begin: f64,
        end: f64,
        factor: f64,
        shift: f32,
        corrections: Vec<Correction>,
    }

    struct Lyrics {
        lead: Voice,
        second: Voice,
        duet: Voice,
        tempos: Vec<Tempo>,
        warnings: Vec<String>,
        short_notes: Vec<u32>,
        skipped_breaks: u32,
        overlaps: u32,
    }

    struct Singer {
        id: String,
        name: String,
    }

    #[derive(Default)]
    struct XmlHeader {
        title: String,
        artist: String,
        bpm: f32,
        singers: Vec<Singer>,
    }

    struct XmlNote {
        lyric: String,
        pitch: i32,
        duration: f64,
        freestyle: bool,
        bonus: bool,
    }

    struct Sentence {
        singer: String,
        has_singer: bool,
        section: String,
        has_section: bool,
        notes: Vec<XmlNote>,
    }

    struct Section {
        begin: f64,
        name: String,
    }

    struct Melody {
        voice: Voice,
        sections: Vec<Section>,
    }

    struct Timeline {
        tempos: Vec<Tempo>,
        beats: Vec<f64>,
        sections: Vec<Section>,
        preview: f64,
    }

    extern "Rust" {
        fn timeline() -> Timeline;
        fn cached_bpm(self: &mut Timeline, bpm: f64);
        fn append_beats(self: &mut Timeline, beats: Vec<f64>);
        fn vocal_part(id: &str, name: &str) -> VocalPart;
        fn vocal_parts(count: usize) -> VocalParts;
        fn insert(self: &mut VocalParts, track: VocalPart);
        fn find(self: &VocalParts, id: &str) -> usize;
        fn resolve(self: &VocalParts, id: &str) -> usize;
        fn at_index(self: &mut VocalParts, index: usize) -> &mut VocalPart;
        fn drop_notes(self: &mut VocalParts);
        fn append(self: &mut VocalLine, syllable: Syllable);
        fn syllable(self: &VocalLine, index: usize) -> &str;

        fn description(self: &SongInfo) -> String;
        fn singstar(
            sentences: Vec<Sentence>,
            tempos: &[Tempo],
            player: u32,
            players: u32,
        ) -> Result<Melody>;
        fn is_ini(input: &str) -> bool;
        fn ini_fields(input: &str, line: &mut u32) -> Vec<Field>;
        fn cached_dance() -> DanceTracks;
        fn drop_steps(self: &mut DanceTracks);
        fn find_steps(self: &DanceTracks, mode: &str, level: u32) -> usize;
        fn steps(
            input: &str,
            tempos: &[Tempo],
            line: &mut u32,
            last: &mut u32,
        ) -> Result<Vec<Steps>>;
    }
}
use ffi::{Arrow, Field, Steps, Tempo};

pub fn is_ini(input: &str) -> bool {
    input.as_bytes()[..input.len().min(1024)]
        .split(|c| matches!(c, b'\r' | b'\n'))
        .any(|s| {
            let Some((header, tail)) = s.trim_ascii_start().split_at_checked(6) else {
                return false;
            };
            header.eq_ignore_ascii_case(b"[song]")
                && matches!(tail.trim_ascii_start().first(), None | Some(b';' | b'#'))
        })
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
    for raw in input.split_terminator('\n') {
        *line += 1;
        let s = raw.trim_ascii();
        if s.starts_with('[') {
            if s.to_ascii_lowercase().contains("[song]") {
                continue;
            }
            return fields;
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

pub fn steps(
    input: &str,
    tempos: &[Tempo],
    line: &mut u32,
    last: &mut u32,
) -> Result<Vec<Steps>, String> {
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
            "dance-single"
                | "dance-double"
                | "dance-solo"
                | "pump-single"
                | "ez2-single"
                | "ez2-real"
                | "para-single"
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

fn tempo(map: &mut Vec<Tempo>, tick: f64, bpm: f32, gap: f64) -> Result<(), &'static str> {
    if !(1.0..1e12).contains(&f64::from(bpm)) {
        return Err("Invalid BPM value");
    }
    if map.last().is_some_and(|t| t.tick >= tick) {
        map.pop();
    }
    let begin = if map.is_empty() && tick == 0.0 {
        gap
    } else {
        seconds(map, tick)?
    };
    map.push(Tempo {
        tick,
        begin,
        step: 15.0 / f64::from(bpm),
    });
    Ok(())
}

pub fn initial_tempo(bpm: f32, gap: f64) -> Result<Tempo, &'static str> {
    if !(1.0..1e12).contains(&f64::from(bpm)) {
        return Err("Invalid BPM value");
    }
    Ok(Tempo {
        tick: 0.0,
        begin: gap,
        step: 15.0 / f64::from(bpm),
    })
}
