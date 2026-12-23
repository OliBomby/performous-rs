//! MIDI arrangements stay in Rust storage from parsing through gameplay.
//! The selector iterates the original descending track-name order.
use super::{
    base_pitch,
    types::{Band, Lane, Part},
};

pub fn cached_band(keyboard: bool, drums: bool, guitars: bool) -> Band {
    let mut band = Band::default();
    if keyboard {
        band.add_header("Keyboard");
    }
    if drums {
        for name in ["Drums", "Drums snare", "Drums cymbals", "Drums toms"] {
            band.add_header(name);
        }
    }
    if guitars {
        band.add_header("Guitar");
    }
    band
}

impl Band {
    fn index(&self, name: &str) -> Result<usize, usize> {
        self.parts
            .binary_search_by(|part| name.cmp(part.name.as_str()))
    }
    pub fn add_header(&mut self, name: &str) {
        if let Err(index) = self.index(name) {
            self.parts.insert(
                index,
                Part {
                    name: name.into(),
                    frets: Vec::new(),
                },
            );
        }
    }
    pub fn has(&self, name: &str) -> bool {
        self.index(name).is_ok()
    }
    pub fn part_index(&self, name: &str) -> Result<usize, &'static str> {
        self.index(name).map_err(|_| "Missing instrument track")
    }
    pub fn drop_notes(&mut self) {
        for part in &mut self.parts {
            part.frets.clear();
        }
    }
    pub(crate) fn has_guitars(&self) -> bool {
        self.parts.iter().any(Part::is_guitar)
    }
}

impl Part {
    pub(crate) fn is_drum(&self) -> bool {
        matches!(
            self.name.as_str(),
            "Drums" | "Drums snare" | "Drums cymbals" | "Drums toms"
        )
    }
    pub(crate) fn is_guitar(&self) -> bool {
        self.name != "Keyboard" && !self.is_drum()
    }
    pub fn lane_mut(&mut self, pitch: u32) -> &mut Lane {
        let index = self
            .frets
            .binary_search_by_key(&pitch, |lane| lane.pitch)
            .unwrap_or_else(|i| {
                self.frets.insert(
                    i,
                    Lane {
                        pitch,
                        notes: Vec::new(),
                    },
                );
                i
            });
        &mut self.frets[index]
    }
    pub(crate) fn supports(&self, level: u32) -> bool {
        let base = base_pitch(level);
        base != 0
            && self
                .frets
                .iter()
                .any(|l| (base..base + 5).contains(&l.pitch))
    }
}
