//! Playable tracks in song order and the list of levels offered by the join menu.
use super::types::{Change, Choice, Panel, Search, Track};
use crate::input::types::DevType;

pub struct Tracks {
    device: DevType,
    entries: Vec<Track>,
    index: usize,
}

pub fn tracks(device: DevType) -> Box<Tracks> {
    Box::new(Tracks {
        device,
        entries: Vec::new(),
        index: 0,
    })
}

pub fn level_name(device: DevType, level: i32) -> &'static str {
    let labels = if device == DevType::DANCEPAD {
        ["Beginner", "Easy", "Medium", "Hard", "Challenge"]
    } else {
        ["Kids", "Easy", "Medium", "Hard", "Expert"]
    };
    labels.get(level as usize).copied().unwrap_or_default()
}

impl Tracks {
    pub fn add_band(&mut self, band: &crate::guitar::types::Band) {
        for part in &band.parts {
            if !self.accepts(&part.name) {
                continue;
            }
            self.entries.push(Track {
                name: part.name.clone(),
                levels: (0..5)
                    .filter(|&level| part.supports(level as u32))
                    .collect(),
            });
        }
    }

    fn accepts(&self, name: &str) -> bool {
        let drum = matches!(
            name,
            "Drums" | "Drums snare" | "Drums cymbals" | "Drums toms"
        );
        name != "Keyboard" && drum == (self.device == DevType::DRUMS)
    }

    pub fn add_dance(&mut self, charts: &crate::charts::types::DanceTracks) {
        for modes in charts.tracks.chunk_by(|a, b| a.mode == b.mode) {
            self.entries.push(Track {
                name: modes[0].mode.clone(),
                levels: modes
                    .iter()
                    .map(|t| i32::from(t.difficulty))
                    .filter(|&level| level < 5)
                    .collect(),
            });
        }
    }

    pub fn start(&mut self, number: usize) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        self.index = if self.device == DevType::DANCEPAD {
            self.entries
                .iter()
                .position(|t| t.name == "dance-single")
                .unwrap_or(0)
        } else {
            number % self.entries.len()
        };
        true
    }

    pub fn cycle(&mut self, delta: i32) {
        let len = self.entries.len();
        if len == 0 {
            return;
        }
        if delta == 0 && self.device == DevType::DANCEPAD {
            self.start(0);
        } else if delta < 0 {
            self.index = self.index.checked_sub(1).unwrap_or(len - 1);
        } else {
            self.index = (self.index + 1) % len;
        }
    }

    pub fn choose(&mut self, name: &str) -> bool {
        if let Some(position) = self.entries.iter().position(|t| t.name == name) {
            self.index = position;
            true
        } else {
            false
        }
    }

    pub fn index(&self) -> usize {
        self.index
    }
    pub fn entries(&self) -> &[Track] {
        &self.entries
    }
    pub fn current(&self) -> &str {
        self.entries.get(self.index).map_or("", |t| &t.name)
    }
    pub fn levels(&self) -> &[i32] {
        self.entries.get(self.index).map_or(&[], |t| &t.levels)
    }
    pub fn neck(&self) -> &'static str {
        Self::artwork(self.current())
    }

    pub fn alternate_neck(&self) -> &'static str {
        let current = self.neck();
        self.entries
            .iter()
            .map(|t| Self::artwork(&t.name))
            .find(|&name| name != current)
            .unwrap_or_default()
    }

    fn artwork(name: &str) -> &'static str {
        match name {
            "Drums" => "drumneck.svg",
            "Bass" => "bassneck.svg",
            _ => "guitarneck.svg",
        }
    }

    /// The scoring engine can still reject a chart with too few usable chords.
    pub fn candidates(&self, search: Search, current: i32, delta: i32) -> Vec<i32> {
        let levels = self.levels();
        let mut order = Vec::with_capacity(levels.len());
        let mut offer = |level| {
            if levels.contains(&level) && !order.contains(&level) {
                order.push(level);
            }
        };
        match search {
            Search::Initial => {
                for level in [2, 1, 3, 4, 0] {
                    offer(level);
                }
            }
            Search::Keep => {
                offer(current);
                for &level in levels {
                    offer(level);
                }
            }
            Search::Step if self.device == DevType::DANCEPAD => {
                let first = current.saturating_add(delta);
                if delta < 0 {
                    for &level in levels.iter().rev().filter(|&&level| level <= first) {
                        offer(level);
                    }
                } else {
                    for &level in levels.iter().filter(|&&level| level >= first) {
                        offer(level);
                    }
                }
            }
            Search::Step => {
                // A backwards step at Kids must wrap without producing a negative index.
                for step in 1..5 {
                    let level = (current.rem_euclid(5) + step * delta.rem_euclid(5)) % 5;
                    if level == current {
                        break;
                    }
                    offer(level);
                }
            }
        }
        order
    }

    pub fn change(&self, track: usize, difficulty: usize, current: i32, rejoin: bool) -> Change {
        let mut update = Change {
            choice: Choice::Keep,
            level: current,
        };
        if self.device != DevType::DRUMS && track != self.index && track < self.entries.len() {
            update.choice = Choice::Track;
        } else if let Some(&level) = self.levels().get(difficulty).filter(|&&l| l != current) {
            update.choice = Choice::Level;
            update.level = level;
        } else if rejoin {
            update.choice = Choice::Rejoin;
        }
        update
    }

    pub fn adjust(&mut self, panel: &Panel, current: i32) -> Change {
        let index = usize::from(panel.track);
        let change = self.change(index, usize::from(panel.difficulty), current, panel.rejoin);
        if change.choice == Choice::Track {
            // The original selector looked up the chosen option by name.
            let name = &self.entries[index].name;
            self.index = self
                .entries
                .iter()
                .position(|t| t.name == *name)
                .unwrap_or(index);
        }
        change
    }

    pub(super) fn device(&self) -> DevType {
        self.device
    }

    pub fn mode_name(&self, level: i32, keyboard: bool) -> String {
        let suffix = if keyboard && self.device == DevType::DANCEPAD {
            " (kbd)"
        } else {
            ""
        };
        format!(
            "{} - {}{suffix}",
            self.current(),
            level_name(self.device, level)
        )
    }
}
