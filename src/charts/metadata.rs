//! Header fields, decimal parsing, and StepMania tempo and stop maps.
use super::types::{DanceChart, Metadata, SongInfo, Stop, Tempo};
use super::{ini_fields, seconds, steps, tempo};

use crate::number::{integer, number, numeric_prefix};

impl SongInfo {
    /// Move header strings once. Filename hints and parser state are still
    /// needed for file discovery and the tempo map. Version is cache-only.
    pub fn take_metadata(&mut self, source: &mut Metadata) {
        use std::mem::take;
        self.title = take(&mut source.title);
        self.artist = take(&mut source.artist);
        self.edition = take(&mut source.edition);
        self.tags = take(&mut source.tags);
        self.year = source.year;
        self.language = take(&mut source.language);
        self.creator = take(&mut source.creator);
        self.provider = take(&mut source.provider);
        self.comment = take(&mut source.comment);
        self.genre = take(&mut source.genre);
        self.start = source.start;
        self.end = source.end;
        self.video_gap = source.video_gap;
    }

    pub fn description(&self) -> String {
        format!("{}  by  {}", self.title, self.artist)
    }

    /// The native path formatter may return bytes outside UTF-8. Leave
    /// replacement of those sequences to the same ICU search as before.
    pub fn search_text(&self, folder: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        self.search_text_into(folder, &mut bytes);
        bytes
    }

    pub(crate) fn search_text_into(&self, folder: &[u8], bytes: &mut Vec<u8>) {
        let fields = [&self.title, &self.artist, &self.genre, &self.edition];
        let size = fields.iter().map(|text| text.len() + 1).sum::<usize>() + folder.len();
        bytes.clear();
        bytes.reserve(size);
        for text in fields {
            bytes.extend_from_slice(text.as_bytes());
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(folder);
    }
}

pub fn ini_header(input: &str, line: &mut u32) -> Result<Metadata, String> {
    let mut info = Metadata::default();
    let mut end = 0;
    for field in ini_fields(input, &mut end) {
        *line = field.line;
        let v = field.value;
        match field.key.as_str() {
            "name" => info.title = v,
            "artist" => info.artist = v,
            "cover" => info.cover = v,
            "background" => info.background = v,
            "video" => info.video = v,
            "genre" => info.genre = v,
            "frets" => info.creator = v,
            "delay" => info.start = number::<f64>(&v)? / 1000.0,
            "video_start_time" => info.video_gap = number::<f64>(&v)? / 1000.0,
            "preview_start_time" => info.preview_start = number::<f64>(&v)? / 1000.0,
            _ => (),
        }
    }
    *line = end;
    Ok(info)
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: String::new(),
            edition: String::new(),
            genre: String::new(),
            creator: String::new(),
            language: String::new(),
            provider: String::new(),
            comment: String::new(),
            tags: String::new(),
            cover: String::new(),
            background: String::new(),
            video: String::new(),
            audio: String::new(),
            instrumental: String::new(),
            vocals: String::new(),
            singers: Default::default(),
            year: 0,
            start: 0.0,
            end: 0.0,
            video_gap: 0.0,
            preview_start: f64::NAN,
            bpm: 0.0,
            gap: 0.0,
            relative: false,
            body: 0,
        }
    }
}

pub fn txt_header(
    input: &str,
    line: &mut u32,
    full: bool,
    turkic: bool,
) -> Result<Metadata, String> {
    let mut info = Metadata::default();
    for row in input.split_inclusive('\n') {
        *line += 1;
        let raw = row.strip_suffix('\n').unwrap_or(row);
        if !raw.is_empty() && !raw.starts_with('#') {
            return Ok(info);
        }
        info.body += row.len();
        if raw.is_empty() {
            continue;
        }
        let (key, value) = raw[1..]
            .split_once(':')
            .ok_or("Invalid txt format, should be #key:value")?;
        let v = value.trim_ascii();
        if turkic && key.contains('i') {
            continue;
        }
        let key = key.trim_ascii().to_uppercase();
        if let Some(number) = key
            .strip_prefix("DUETSINGERP")
            .or_else(|| key.strip_prefix('P'))
            && let Some(id) = super::ultrastar::player_number(number)
        {
            // Even an unnamed part declares this marker to be a single voice.
            info.singers.insert(id, v.to_owned());
            continue;
        }
        if v.is_empty() {
            continue;
        }
        match key.as_str() {
            "BPM" => info.bpm = number(v)?,
            "RELATIVE" => {
                info.relative = match v.to_ascii_lowercase().as_str() {
                    "yes" | "1" => true,
                    "no" | "0" => false,
                    _ => return Err(format!("Invalid boolean value: {v}")),
                }
            }
            "GAP" => info.gap = number::<f64>(v)? * 1e-3,
            _ if full => (),
            "TITLE" => info.title = v.trim_start_matches([' ', ':']).into(),
            "ARTIST" => info.artist = v.into(),
            "EDITION" => info.edition = v.into(),
            "GENRE" => info.genre = v.into(),
            "CREATOR" => info.creator = v.into(),
            "LANGUAGE" => info.language = v.into(),
            "PROVIDEDBY" => info.provider = v.into(),
            "COMMENT" => info.comment = v.into(),
            "TAGS" => info.tags = v.into(),
            "COVER" => info.cover = v.into(),
            "MP3" | "AUDIO" => info.audio = v.into(),
            "INSTRUMENTAL" => info.instrumental = v.into(),
            "VOCALS" => info.vocals = v.into(),
            "VIDEO" => info.video = v.into(),
            "BACKGROUND" => info.background = v.into(),
            "START" => info.start = number(v)?,
            "END" => info.end = number(v)?,
            "YEAR" => info.year = integer(v)?,
            "VIDEOGAP" => info.video_gap = number(v)?,
            "PREVIEWSTART" => info.preview_start = number(v)?,
            _ => (),
        }
    }
    *line += 1;
    Ok(info)
}

// StepMania uses pairs of stream-extracted numbers separated by one
// non-space character. The reference stops reading at the first bad pair.
fn pairs(mut text: &str) -> impl Iterator<Item = (f64, f64)> + '_ {
    fn read(s: &mut &str) -> Option<f64> {
        let field = numeric_prefix(s, true)?;
        *s = &s.trim_ascii_start()[field.len()..];
        field.parse::<f64>().ok().filter(|n| n.is_finite())
    }
    fn skip(s: &str) -> Option<&str> {
        let mut chars = s.trim_ascii_start().chars();
        chars.next()?;
        Some(chars.as_str())
    }
    std::iter::from_fn(move || {
        let a = read(&mut text)?;
        text = skip(text)?;
        let b = read(&mut text)?;
        text = skip(text).unwrap_or_default();
        Some((a * 4.0, b))
    })
}

pub fn stepmania(
    input: &str,
    line: &mut u32,
    cached: &[Tempo],
    full: bool,
) -> Result<DanceChart, String> {
    let mut meta = Metadata::default();
    let mut tempos = cached.to_vec();
    let mut stops = Vec::new();
    let mut last = 0;
    let mut rest = input;
    let mut tracks = Vec::new();
    fn get<'a>(input: &mut &'a str, line: &mut u32) -> Option<&'a str> {
        *line += 1;
        if input.is_empty() {
            return None;
        }
        let (row, rest) = input.split_once('\n').unwrap_or((*input, ""));
        *input = rest;
        Some(row.trim_ascii())
    }
    while let Some(row) = get(&mut rest, line) {
        if row.is_empty() || row.starts_with("//") || row.starts_with(';') {
            continue;
        }
        let (key, value) = row
            .split_once(':')
            .ok_or("Invalid sm format, should be #key:value")?;
        let key = key.get(1..).unwrap_or("").trim_ascii();
        if key == "NOTES" {
            tracks = steps(rest, &tempos, line, &mut last)?;
            break;
        }
        let mut value = value.trim_ascii().to_owned();
        while !value.ends_with(';') {
            value.push_str(get(&mut rest, line).ok_or_else(|| {
                format!("Invalid format, semicolon missing after value of {key}")
            })?);
        }
        value.pop();
        if value.is_empty() {
            continue;
        }
        match key {
            "OFFSET" => meta.gap = -number::<f64>(&value)?,
            "BPMS" => {
                for (tick, bpm) in pairs(&value) {
                    // Performous uses the zero-beat rate for later changes too.
                    if tick == 0.0 {
                        meta.bpm = bpm as f32;
                    }
                    tempo(&mut tempos, tick, meta.bpm, meta.gap)?;
                }
            }
            "STOPS" => {
                stops.extend(pairs(&value).map(|(begin, duration)| Stop { begin, duration }))
            }
            _ if full => (),
            "TITLE" => meta.title = value.trim_start_matches([' ', ':']).into(),
            "ARTIST" => meta.artist = value.trim_start_matches(' ').into(),
            "BANNER" => meta.cover = value,
            "MUSIC" => meta.audio = value,
            "BACKGROUND" => meta.background = value,
            "SAMPLESTART" => meta.preview_start = number(&value)?,
            _ => (),
        }
    }
    if tracks.is_empty() {
        return Err("No note data in the file".into());
    }
    for stop in &mut stops {
        stop.begin = if tempos.is_empty() && stop.begin == 0.0 {
            meta.gap
        } else {
            seconds(&tempos, stop.begin)?
        };
    }
    let mut beats = Vec::new();
    if full {
        for tick in (0..last).step_by(4) {
            beats.push(seconds(&tempos, f64::from(tick))?);
        }
    }
    Ok(DanceChart {
        meta,
        tempos,
        stops,
        beats,
        tracks,
    })
}
