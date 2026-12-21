//! StepMania modes keep the first chart for each mode and difficulty.
use super::types::{DanceTracks, Steps, Stop};

pub fn dance_tracks(mut tracks: Vec<Steps>, stops: Vec<Stop>) -> DanceTracks {
    tracks.sort_by(|a, b| a.mode.cmp(&b.mode).then(a.difficulty.cmp(&b.difficulty)));
    tracks.dedup_by(|a, b| a.mode == b.mode && a.difficulty == b.difficulty);
    DanceTracks { tracks, stops }
}

pub fn cached_dance() -> DanceTracks {
    DanceTracks {
        tracks: vec![Steps {
            mode: "dance-single".into(),
            ..Default::default()
        }],
        stops: Vec::new(),
    }
}

impl DanceTracks {
    pub fn drop_steps(&mut self) {
        self.tracks.dedup_by(|a, b| a.mode == b.mode);
        for track in &mut self.tracks {
            track.description.clear();
            track.arrows = Vec::new();
        }
    }

    pub fn find_steps(&self, mode: &str, level: u32) -> usize {
        self.tracks
            .binary_search_by(|t| {
                t.mode
                    .as_str()
                    .cmp(mode)
                    .then(u32::from(t.difficulty).cmp(&level))
            })
            .unwrap_or(self.tracks.len())
    }
}
