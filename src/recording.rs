//! Version-one game reports. Record raw engine calls in their original order.
//! No names, paths, lyrics or audio are included in the exported data.
use crate::{charts, guitar, library::path, output::numbered};
use crate::{guitar::types::Settings, input::types::SourceType};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Instrument {
    Guitar,
    Drums,
    Dance,
}

pub struct Options {
    pub instrument: Instrument,
    pub source: SourceType,
    pub delay: f64,
    pub settings: Settings,
    pub lefty: bool,
    pub pro: bool,
    pub bre: bool,
}

pub struct Selection {
    pub track: String,
    pub level: u32,
}

enum Event {
    Frame(f64, f64),
    Draw(f64, f64),
    Pressed(u32, bool),
    Input(u32, f64, f64, f64),
    State(f64, u32, f64),
    Chart(usize),
    Rejoin,
}

// Stream directly into the report file. Never build a second event list as JSON values.
impl Serialize for Event {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Frame(time, wall) => ("f", time, wall).serialize(serializer),
            Self::Draw(time, wall) => ("d", time, wall).serialize(serializer),
            Self::Pressed(num, down) => ("p", num, down).serialize(serializer),
            Self::Input(button, value, whammy, time) if time.is_finite() => {
                ("i", button, value, whammy, time).serialize(serializer)
            }
            Self::Input(button, value, whammy, _) => {
                ("i", button, value, whammy).serialize(serializer)
            }
            Self::State(score, streaks, meter) => {
                ("s", score, streaks >> 16, streaks & 0xffff, meter).serialize(serializer)
            }
            Self::Chart(index) => ("c", index).serialize(serializer),
            Self::Rejoin => ["j"].serialize(serializer),
        }
    }
}

pub struct Recorder {
    start: Instant,
    events: Vec<Event>,
    charts: Vec<Selection>,
    last: (f64, i32, i32, f64),
}

pub fn recorder() -> Recorder {
    Recorder {
        start: Instant::now(),
        events: Vec::with_capacity(100_000),
        charts: Vec::new(),
        last: (0.0, 0, 0, 0.0),
    }
}

impl Recorder {
    fn elapsed(&self) -> f64 {
        // Match duration<double>(Clock::now() - start) at nanosecond resolution.
        self.start.elapsed().as_nanos() as f64 / 1e9
    }
    pub fn frame(&mut self, time: f64) {
        self.events.push(Event::Frame(time, self.elapsed()));
    }
    pub fn draw(&mut self, time: f64) {
        self.events.push(Event::Draw(time, self.elapsed()));
    }
    pub fn pressed(&mut self, num: u32, down: bool) {
        self.events.push(Event::Pressed(num, down));
    }
    pub fn input(&mut self, button: u32, value: f64, whammy: f64) {
        self.input_at(f64::NAN, button, value, whammy);
    }
    /// Song seconds after controller calibration, before resolving dance stops.
    pub fn input_at(&mut self, time: f64, button: u32, value: f64, whammy: f64) {
        self.events.push(Event::Input(button, value, whammy, time));
    }
    pub fn rejoin(&mut self) {
        self.events.push(Event::Rejoin);
    }
    pub fn state(&mut self, score: f64, streak: i32, longest: i32, meter: f64) {
        let state = (score, streak, longest, meter);
        if state != self.last {
            self.last = state;
            let packed = (streak as u32) << 16 | longest as u32;
            self.events.push(Event::State(score, packed, meter));
        }
    }
    pub fn chart(&mut self, track: &str, level: u32) {
        let index = self
            .charts
            .iter()
            .position(|c| c.level == level && c.track == track)
            .unwrap_or_else(|| {
                self.charts.push(Selection {
                    track: track.to_owned(),
                    level,
                });
                self.charts.len() - 1
            });
        self.events.push(Event::Chart(index));
    }
    pub fn charts(&self) -> &[Selection] {
        &self.charts
    }
}

impl Selection {
    pub fn includes(&self, pitch: u32) -> bool {
        let base = guitar::base_pitch(self.level);
        (base..base + 5).contains(&pitch) || matches!(pitch, 103 | 110..=112 | 124)
    }
}

fn fingerprint(filename: &Path) -> io::Result<String> {
    if !filename.is_file() {
        return Ok(String::new());
    }
    let Ok(mut file) = File::open(filename) else {
        return Ok(String::new());
    };
    let mut buffer = [0; 16384];
    let mut hash = 14695981039346656037u64;
    loop {
        let len = file.read(&mut buffer)?;
        if len == 0 {
            break;
        }
        for &byte in &buffer[..len] {
            hash = (hash ^ u64::from(byte)).wrapping_mul(1099511628211);
        }
    }
    Ok(format!("fnv1a64:{hash:016x}"))
}

fn platform() -> &'static str {
    match std::env::consts::OS {
        os @ ("windows" | "macos" | "linux") => os,
        "freebsd" | "netbsd" | "openbsd" | "dragonfly" => "bsd",
        _ => "unix",
    }
}

#[derive(Serialize)]
struct Report<'a> {
    environment: Value,
    format: &'static str,
    #[serde(rename = "formatVersion")]
    version: u32,
    performous: &'a str,
    players: [Player<'a>; 1],
    song: Value,
}

#[derive(Serialize)]
struct Player<'a> {
    charts: Vec<Chart<'a>>,
    device: &'static str,
    events: &'a [Event],
    instrument: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    lefty: Option<bool>,
    #[serde(rename = "proMode", skip_serializing_if = "Option::is_none")]
    pro: Option<bool>,
    settings: Value,
}

#[derive(Serialize)]
struct Chart<'a> {
    difficulty: &'static str,
    level: u32,
    notes: Notes<'a>,
    track: &'a str,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Notes<'a> {
    Band(BTreeMap<String, &'a [guitar::types::Span]>),
    Dance(&'a [charts::types::Arrow]),
}

impl Serialize for guitar::types::Span {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        [self.begin, self.end].serialize(serializer)
    }
}

impl Serialize for charts::types::Arrow {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (self.begin, self.end, self.panel, char::from(self.kind)).serialize(serializer)
    }
}

impl Selection {
    fn export<'a>(
        &'a self,
        lanes: &'a [guitar::types::Lane],
        steps: Option<&'a [charts::types::Arrow]>,
    ) -> io::Result<Chart<'a>> {
        use crate::input::types::DevType;
        let device = if steps.is_some() {
            DevType::DANCEPAD
        } else {
            DevType::GUITAR
        };
        let difficulty = crate::instrument::level_name(device, self.level as i32);
        if difficulty.is_empty() {
            return Err(io::Error::other("Invalid chart difficulty"));
        }
        let notes = match steps {
            Some(steps) => Notes::Dance(steps),
            None => Notes::Band(
                lanes
                    .iter()
                    .filter(|l| self.includes(l.pitch))
                    .map(|l| (l.pitch.to_string(), l.notes.as_slice()))
                    .collect(),
            ),
        };
        Ok(Chart {
            difficulty,
            level: self.level,
            notes,
            track: &self.track,
        })
    }
}

impl Recorder {
    pub fn save_band(
        &self,
        root: &[u8],
        notes: &[u8],
        version: &str,
        options: Options,
        band: &guitar::types::Band,
    ) -> io::Result<Vec<u8>> {
        let charts = self
            .charts
            .iter()
            .map(|selection| {
                let index = band
                    .part_index(&selection.track)
                    .map_err(io::Error::other)?;
                selection.export(&band.parts[index].frets, None)
            })
            .collect::<io::Result<_>>()?;
        self.write_report(root, notes, version, options, charts, &[])
    }

    pub fn save_dance(
        &self,
        root: &[u8],
        notes: &[u8],
        version: &str,
        options: Options,
        dance: &charts::types::DanceTracks,
    ) -> io::Result<Vec<u8>> {
        let charts = self
            .charts
            .iter()
            .map(|selection| {
                let index = dance.find_steps(&selection.track, selection.level);
                let steps = dance
                    .tracks
                    .get(index)
                    .ok_or_else(|| io::Error::other("Missing recorded chart"))?;
                selection.export(&[], Some(&steps.arrows))
            })
            .collect::<io::Result<_>>()?;
        self.write_report(root, notes, version, options, charts, &dance.stops)
    }

    fn write_report(
        &self,
        root: &[u8],
        notes: &[u8],
        version: &str,
        options: Options,
        charts: Vec<Chart<'_>>,
        stops: &[charts::types::Stop],
    ) -> io::Result<Vec<u8>> {
        let notes = path(notes)?;
        let extension = notes
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let mut song = json!({"fingerprint":fingerprint(&notes)?, "format":extension});
        let mut settings = json!({
            "audio/controller_delay": options.delay,
            "game/instrument_miss_penalty": options.settings.miss_penalty,
        });
        let dance = options.instrument == Instrument::Dance;
        if dance {
            song["stops"] =
                Value::Array(stops.iter().map(|s| json!([s.begin, s.duration])).collect());
        } else {
            song["hasBRE"] = options.bre.into();
            for (name, value) in ["kids", "easy", "medium", "hard", "expert"]
                .into_iter()
                .zip(options.settings.miss_volume_percent)
            {
                settings[format!("audio/miss_volume_{name}")] = value.into();
            }
        }
        let player = Player {
            charts,
            device: match options.source {
                SourceType::KEYBOARD => "keyboard",
                SourceType::JOYSTICK => "joystick",
                SourceType::MIDI => "midi",
                _ => "other",
            },
            events: &self.events,
            instrument: match options.instrument {
                Instrument::Guitar => "guitar",
                Instrument::Drums => "drums",
                Instrument::Dance => "dance",
            },
            lefty: (!dance).then_some(options.lefty),
            pro: (!dance).then_some(options.pro),
            settings,
        };
        let report = Report {
            environment: json!({"os":platform()}),
            format: "performous-game-report",
            version: 1,
            performous: version,
            players: [player],
            song,
        };
        let dir = path(root)?.join("reports");
        fs::create_dir_all(&dir)?;
        let filename = numbered(
            &dir,
            |n| format!("performous-report-{n}.json"),
            |out| {
                serde_json::to_writer(&mut *out, &report)?;
                out.write_all(if cfg!(windows) { b"\r\n" } else { b"\n" })
            },
        )?;
        Ok(filename.into_os_string().into_encoded_bytes())
    }
}
