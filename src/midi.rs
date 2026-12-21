//! Standard MIDI files used by Frets on Fire and Rock Band charts.
//! Text stays in its original encoding until the desktop charset detector runs.
use crate::number::{TOLERANCE, nearly_equal};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};

pub mod types {
    use crate::guitar::types::Part;

    pub struct Notes {
        pub file: File,
        pub instruments: Vec<Part>,
        pub reversed: u32,
    }

    #[derive(Default)]
    pub struct File {
        pub format: u16,
        pub division: u16,
        pub ts_last: u32,
        pub tempochanges: Vec<Tempo>,
        pub tracks: Vec<Track>,
        pub sections: Vec<Section>,
        pub has_bre: bool,
    }

    pub struct Tempo {
        pub tick: u32,
        pub value: u32,
        // Accumulated microseconds times division, before integer rounding.
        pub elapsed: u64,
    }

    pub struct Section {
        pub name: Vec<u8>,
        pub begin: f64,
    }

    pub struct Track {
        pub name: String,
        pub vocal: bool,
        pub lanes: Vec<Lane>,
        pub lyrics: Vec<Lyric>,
    }

    #[derive(Default)]
    pub struct Arrangement {
        pub beats: Vec<f64>,
        pub instruments: Vec<Part>,
        pub reversed: u32,
    }

    pub struct Lane {
        pub pitch: u8,
        pub notes: Vec<Note>,
    }

    pub struct Note {
        pub begin: u32,
        pub end: u32,
    }

    pub struct Lyric {
        pub text: Vec<u8>,
        pub pitch: u8,
        pub begin: u32,
        pub end: u32,
    }
}

use crate::charts::types::{Syllable, Voice};
use crate::library::types::Chart;
use types::{File, Lane, Lyric, Note, Section, Tempo, Track};

const MAX_BEATS: u32 = 8 * 1024 * 1024;
const DEFAULT_TEMPO: u32 = 500_000;
type Parsed<T> = Result<T, &'static str>;

const TRUNCATED: &str = "Read past the end of RIFF chunk";

struct Reader<R> {
    stream: R,
    remaining: u64,
}

impl<R: BufRead> Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> Parsed<()> {
        self.remaining = self
            .remaining
            .checked_sub(buf.len() as u64)
            .ok_or(TRUNCATED)?;
        self.stream.read_exact(buf).map_err(|_| TRUNCATED)
    }

    fn skip(&mut self, mut count: u64) -> Parsed<()> {
        self.remaining = self.remaining.checked_sub(count).ok_or(TRUNCATED)?;
        while count != 0 {
            let buffer = self.stream.fill_buf().map_err(|_| TRUNCATED)?;
            if buffer.is_empty() {
                return Err(TRUNCATED);
            }
            let n = count.min(buffer.len() as u64);
            self.stream.consume(n as usize);
            count -= n;
        }
        Ok(())
    }

    fn bytes<const N: usize>(&mut self) -> Parsed<[u8; N]> {
        let mut bytes = [0; N];
        self.read(&mut bytes)?;
        Ok(bytes)
    }
    fn byte(&mut self) -> Parsed<u8> {
        Ok(self.bytes::<1>()?[0])
    }
    fn word(&mut self) -> Parsed<u16> {
        Ok(u16::from_be_bytes(self.bytes()?))
    }

    fn chunk<T>(&mut self, name: &[u8; 4], body: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        let id = self.bytes::<4>()?;
        if !id.iter().all(u8::is_ascii_alphabetic) {
            return Err("Invalid RIFF chunk name");
        }
        if &id != name {
            return Err(if name == b"MThd" {
                "Header not found"
            } else {
                "Chunk MTrk not found"
            });
        }
        let length = u64::from(u32::from_be_bytes(self.bytes()?));
        let tail = self.remaining.checked_sub(length).ok_or(TRUNCATED)?;
        self.remaining = length;
        let result = body(self)?;
        // A track may include padding after the end-of-track marker.
        self.skip(self.remaining)?;
        self.remaining = tail;
        Ok(result)
    }

    fn varlen(&mut self) -> Parsed<u32> {
        let mut value = 0;
        for _ in 0..4 {
            let b = self.byte()?;
            value = (value << 7) | u32::from(b & 0x7f);
            if b < 0x80 {
                return Ok(value);
            }
        }
        Err("Too long varlen sequence")
    }

    fn payload(&mut self, count: u32, bytes: &mut Vec<u8>) -> Parsed<()> {
        if u64::from(count) > self.remaining {
            return Err(TRUNCATED);
        }
        bytes.clear();
        bytes
            .try_reserve(count as usize)
            .map_err(|_| "MIDI event too large")?;
        bytes.resize(count as usize, 0);
        self.read(bytes)
    }
}

pub fn load(filename: &[u8]) -> Parsed<File> {
    const OPEN: &str = "Could not open MIDI file";
    let name = crate::library::path(filename).map_err(|_| OPEN)?;
    if !name.is_file() {
        return Err(OPEN);
    }
    let file = std::fs::File::open(name).map_err(|_| OPEN)?;
    let len = file.metadata().map_err(|_| OPEN)?.len();
    read_file(Reader {
        stream: BufReader::new(file),
        remaining: len,
    })
}

fn reopen(chart: &mut Chart) -> Parsed<File> {
    chart.vocals.tracks.clear();
    chart.band.parts.clear();
    load(&chart.midi.bytes)
}

/// The browser needs the list of playable parts and the first tempo only.
pub fn read_header(chart: &mut Chart) -> Parsed<f64> {
    let file = reopen(chart)?;
    for track in file.tracks {
        if track.name.is_empty() || !track.playable() {
            continue;
        }
        if track.vocal {
            chart
                .vocals
                .insert(crate::charts::vocal_part(&track.name, &track.name));
        } else {
            chart.band.add_header(&track.name);
        }
    }
    let tempo = file.tempochanges.first().ok_or("Missing MIDI tempo")?;
    let bpm = 60_000_000.0 / f64::from(tempo.value);
    chart.timeline.initial_bpm(bpm as f32, 0.)?;
    Ok(bpm)
}

/// Install beats before importing lyrics, and publish the instrument
/// tracks only once vocal conversion and normalization have succeeded.
pub fn read_notes(chart: &mut Chart) -> Parsed<types::Notes> {
    let mut file = reopen(chart)?;
    let arrangement = file.arrangement(chart.info.start);
    chart.timeline.append_beats(arrangement.beats);
    file.tracks.retain(|t| t.vocal && !t.name.is_empty());
    Ok(types::Notes {
        file,
        instruments: arrangement.instruments,
        reversed: arrangement.reversed,
    })
}

impl types::Notes {
    pub fn finish_instruments(&mut self, chart: &mut Chart) -> u32 {
        chart.band.parts = std::mem::take(&mut self.instruments);
        chart.has_bre |= self.file.has_bre;
        self.reversed
    }
}

pub fn parse(data: &[u8]) -> Parsed<File> {
    read_file(Reader {
        stream: data,
        remaining: data.len() as u64,
    })
}

fn read_file(mut stream: Reader<impl BufRead>) -> Parsed<File> {
    let (format, count, division) = stream.chunk(b"MThd", |header| {
        Ok((header.word()?, header.word()?, header.word()?))
    })?;
    if format > 1 {
        return Err("Unsupported MIDI format (only 0 and 1 are supported)");
    }
    if (format == 0 && count != 1) || (format == 1 && count < 2) {
        return Err("Invalid number of tracks");
    }
    if division & 0x8000 != 0 {
        return Err("SMPTE type divisions not supported");
    }
    if division == 0 {
        return Err("Invalid MIDI division (zero ticks per quarter note)");
    }
    let mut file = File {
        format,
        division,
        ..Default::default()
    };
    let mut lyric = Vec::new();
    for index in 0..count {
        let mut track = stream.chunk(b"MTrk", |reader| file.read_track(reader, &mut lyric))?;
        if index == 0 && format == 1 {
            continue;
        } // control track
        if track.name.is_empty() && count - format == 1 {
            track.name = "Guitar".into();
        }
        file.tracks.push(track);
    }
    if file.tempochanges.is_empty() {
        file.add_tempo(0, DEFAULT_TEMPO)?;
    }
    // Beat markers are expanded by the renderer. A single seven-byte event
    // can otherwise request two GiB even for an almost empty file.
    let beats = file.ts_last.div_ceil(u32::from(division));
    if beats >= MAX_BEATS || beats.checked_mul(u32::from(division)).is_none() {
        return Err("MIDI beat timeline too large");
    }
    Ok(file)
}

fn track_name(name: &[u8]) -> (&'static str, bool) {
    match name {
        b"T1 GEMS" | b"PART GUITAR" => ("Guitar", false),
        b"PART GUITAR COOP" => ("Coop guitar", false),
        b"PART RHYTHM" => ("Rhythm guitar", false),
        b"PART DRUM" | b"PART DRUMS" => ("Drums", false),
        b"PART BASS" => ("Bass", false),
        b"PART VOCALS" => ("Vocals", true),
        b"PART HARM1" | b"HARM1" => ("Harmonic 1", true),
        b"PART HARM2" | b"HARM2" => ("Harmonic 2", true),
        b"PART HARM3" | b"HARM3" => ("Harmonic 3", true),
        _ => ("", false),
    }
}

impl Track {
    pub fn playable(&self) -> bool {
        self.vocal || self.lanes.iter().any(|lane| lane.notes.len() > 3)
    }
}

impl File {
    pub fn arrangement(&self, start: f64) -> types::Arrangement {
        let mut result = types::Arrangement::default();
        let stride = u32::from(self.division);
        if stride == 0 {
            return result;
        }
        let beats = self.ts_last.div_ceil(stride);
        if beats >= MAX_BEATS || beats.checked_mul(stride).is_none() {
            return result;
        }
        result.beats = (0..=beats)
            .map(|t| self.seconds(t * stride) + start)
            .collect();
        let mut instruments =
            BTreeMap::<&str, BTreeMap<u8, Vec<crate::guitar::types::Span>>>::new();
        for track in &self.tracks {
            if track.vocal || track.name.is_empty() {
                continue;
            }
            let mut last: f64 = 0.0;
            let instrument = instruments.entry(&track.name).or_default();
            for lane in &track.lanes {
                let notes = instrument.entry(lane.pitch).or_default();
                notes.reserve(lane.notes.len());
                for note in &lane.notes {
                    let begin = self.seconds(note.begin) + start;
                    let mut end = self.seconds(note.end) + start;
                    if end == 0.0 {
                        continue;
                    }
                    if begin > end {
                        if !nearly_equal(begin, end, 0.001) {
                            result.reversed = result.reversed.saturating_add(1);
                            continue;
                        }
                        end = begin;
                    }
                    notes.push(crate::guitar::types::Span { begin, end });
                    last = last.max(end);
                }
            }
            if last < 1.0 {
                instruments.remove(track.name.as_str());
            }
        }
        result.instruments = instruments
            .into_iter()
            .rev()
            .map(|(name, lanes)| crate::guitar::types::Part {
                name: name.into(),
                frets: lanes
                    .into_iter()
                    .map(|(pitch, notes)| crate::guitar::types::Lane {
                        pitch: u32::from(pitch),
                        notes,
                    })
                    .collect(),
            })
            .collect();
        result
    }

    fn elapsed(&self, tick: u32) -> u64 {
        // Look up the tempo segment in logarithmic time even for dense tempo maps.
        let i = self.tempochanges.partition_point(|t| t.tick <= tick);
        if i == 0 {
            return u64::from(tick) * u64::from(DEFAULT_TEMPO);
        }
        let change = &self.tempochanges[i - 1];
        change.elapsed + u64::from(tick - change.tick) * u64::from(change.value)
    }

    pub fn seconds(&self, tick: u32) -> f64 {
        let us = self.elapsed(tick) / u64::from(self.division.max(1));
        1e-6 * us as f64
    }

    fn add_tempo(&mut self, tick: u32, value: u32) -> Parsed<()> {
        if value == 0 {
            return Err("Invalid MIDI file (tempo is zero)");
        }
        if let Some(last) = self.tempochanges.last() {
            if tick == last.tick && value == last.value {
                return Ok(());
            }
            if tick <= last.tick {
                return Err("Invalid MIDI file (unexpected tempo change)");
            }
        } else if tick > 0 {
            self.tempochanges.push(Tempo {
                tick: 0,
                value: DEFAULT_TEMPO,
                elapsed: 0,
            });
        }
        self.tempochanges.push(Tempo {
            tick,
            value,
            elapsed: self.elapsed(tick),
        });
        Ok(())
    }

    fn read_track(
        &mut self,
        reader: &mut Reader<impl BufRead>,
        lyric: &mut Vec<u8>,
    ) -> Parsed<Track> {
        let mut notes: BTreeMap<u8, Vec<Note>> = BTreeMap::new();
        let mut lyrics: Vec<Lyric> = Vec::new();
        let (mut name, mut vocal) = ("", false);
        let mut tick = 0u32;
        let mut running = None;
        let mut payload = Vec::new();
        loop {
            tick = tick
                .checked_add(reader.varlen()?)
                .ok_or("MIDI timestamp overflow")?;
            let first = reader.byte()?;
            let status = match first {
                0..=0x7f => running.ok_or(
                    "Invalid MIDI file (first MIDI Event of a track wants running status)",
                )?,
                0x80..=0xef => {
                    running = Some(first);
                    first
                }
                0xf0..=0xf7 => {
                    running = None;
                    first
                }
                _ => first,
            };
            match status {
                0xff => {
                    let kind = reader.byte()?;
                    let count = reader.varlen()?;
                    if !matches!(kind, 1 | 3 | 5 | 0x51) || (kind == 0x51 && count != 3) {
                        reader.skip(u64::from(count))?;
                        match kind {
                            0x2f => break,
                            0x51 => return Err("Invalid tempo change event"),
                            0x58 if count != 4 => return Err("Invalid time signature event"),
                            _ => continue,
                        }
                    }
                    reader.payload(count, &mut payload)?;
                    let bytes = payload.as_slice();
                    match kind {
                        1 if !bytes.starts_with(b"[") => *lyric = bytes.to_vec(),
                        1 if bytes == b"[section big_rock_ending]" => self.has_bre = true,
                        1 => {
                            if let Some(raw) = bytes.strip_prefix(b"[section ") {
                                let name = raw[..raw.len().saturating_sub(1)].to_vec();
                                self.sections.push(Section {
                                    name,
                                    begin: self.seconds(tick),
                                });
                            }
                        }
                        3 => (name, vocal) = track_name(bytes),
                        5 => *lyric = bytes.to_vec(),
                        0x51 => {
                            let [a, b, c] = *bytes else {
                                return Err("Invalid tempo change event");
                            };
                            self.add_tempo(tick, u32::from_be_bytes([0, a, b, c]))?;
                        }
                        _ => {}
                    }
                }
                0xf0 | 0xf7 => {
                    let count = reader.varlen()?;
                    reader.skip(u64::from(count))?;
                }
                0x80..=0xef => {
                    let pitch = if first < 0x80 { first } else { reader.byte()? };
                    let kind = status >> 4;
                    let velocity = if matches!(kind, 12 | 13) {
                        0
                    } else {
                        reader.byte()?
                    };
                    let off = kind == 8 || (kind == 9 && velocity == 0);
                    let lane = notes.entry(pitch).or_default();
                    if off {
                        if let Some(n) = lane.last_mut().filter(|n| n.end == 0) {
                            n.end = tick;
                        }
                    } else {
                        lane.push(Note {
                            begin: tick,
                            end: 0,
                        });
                    }
                    if !vocal || pitch < 20 {
                        continue;
                    }
                    if !off {
                        lyrics.push(Lyric {
                            text: Vec::new(),
                            pitch,
                            begin: tick,
                            end: tick,
                        });
                    } else {
                        if let Some(last) = lyrics.last_mut() {
                            if !lyric.is_empty() {
                                last.text = std::mem::take(lyric);
                                last.end = tick;
                            } else if last.text.is_empty() {
                                lyrics.pop();
                            }
                        }
                        lyric.clear();
                    }
                }
                _ => return Err("Unknown MIDI event"),
            }
        }
        self.ts_last = self.ts_last.max(tick);
        let lanes = notes
            .into_iter()
            .map(|(pitch, notes)| Lane { pitch, notes })
            .collect();
        Ok(Track {
            name: name.into(),
            vocal,
            lanes,
            lyrics,
        })
    }

    pub fn voice(&self, track: &Track, text: Vec<String>, start: f64) -> Parsed<Voice> {
        let mut voice = Voice {
            notes: self.syllables(track, text, start)?,
            ..Voice::default()
        };
        for note in &voice.notes {
            if note.kind != b'-' {
                voice.low = voice.low.min(note.pitch);
                voice.high = voice.high.max(note.pitch);
            }
        }
        Ok(voice)
    }

    pub fn syllables(&self, track: &Track, text: Vec<String>, start: f64) -> Parsed<Vec<Syllable>> {
        let mut out: Vec<Syllable> = Vec::new();
        for (lyric, mut text) in track.lyrics.iter().zip(text) {
            let pitch = lyric.pitch;
            if matches!(pitch, 103 | 116 | 124) {
                continue;
            }
            let pitch = f32::from(pitch);
            let begin = self.seconds(lyric.begin) + start;
            let end = self.seconds(lyric.end) + start;
            let mut kind = b':';
            if pitch > 100.0 {
                let Some(prev) = out.last_mut().filter(|s| s.kind != b'-') else {
                    continue;
                };
                trim_space(&mut prev.text);
                kind = b'-';
            } else {
                match text.as_bytes().last() {
                    Some(b'#') => {
                        kind = b'F';
                        text.pop();
                    }
                    Some(b'^') => {
                        kind = b'*';
                        text.pop();
                    }
                    Some(b'+') => {
                        let prev = out
                            .iter_mut()
                            .rev()
                            .find(|s| s.kind != b'-')
                            .ok_or("The song begins with a slide note")?;
                        trim_space(&mut prev.text);
                        let (previous, from) = (prev.pitch, prev.end);
                        out.push(Syllable {
                            text: "~".into(),
                            pitch,
                            previous,
                            kind: b'+',
                            begin: from,
                            end: begin,
                        });
                        text.pop();
                        text.push('~');
                    }
                    _ => {}
                }
                match text.as_bytes().last() {
                    Some(b'-') => {
                        text.pop();
                    }
                    Some(b'=') => {
                        text.pop();
                        text.push('-');
                    }
                    Some(b'~') | None => {}
                    _ => text.push(' '),
                }
            }
            out.push(Syllable {
                text,
                pitch,
                previous: pitch,
                kind,
                begin,
                end,
            });
        }
        for marker in track
            .lyrics
            .iter()
            .filter(|l| matches!(l.pitch, 103 | 116 | 124))
        {
            let time = self.seconds(marker.begin) + start;
            if let Some(s) = out
                .iter_mut()
                .find(|s| s.kind == b':' && nearly_equal(s.begin, time, TOLERANCE))
            {
                s.kind = if marker.pitch == 124 { b'F' } else { b'*' };
            }
        }
        Ok(out)
    }
}

fn trim_space(s: &mut String) {
    if s.ends_with(' ') {
        s.pop();
    }
}
