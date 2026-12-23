//! Final results are shared by the score window and the player entry screen.
//! Keep the difficulty in the stored track and show its short label on the bar.
use super::types::{Award, Category, Entry, Placement};
use super::{History, active, award, bar};
use crate::animation::Animation;
use crate::charts::types::VocalParts;
use crate::input::types::DevType;
use crate::playback::{Inputs, Output, Singers};
use crate::sing::types::Voices;
use crate::textures::types::Layout;
use crate::vocals::types::StarColor;
use std::cmp::Reverse;

#[derive(Default)]
pub struct Board {
    slide: Option<Animation>,
    rows: Vec<Placement>,
    next: usize,
}

pub fn board() -> Box<Board> {
    Box::default()
}

impl super::types::Bar {
    pub fn place_bar(&self, target: &mut Layout) {
        target.fixed_width(0.09).middle(self.x).bottom_at(0.20);
    }

    pub fn place_score(&self, target: &mut Layout) {
        self.place_text(target, 0.24);
    }

    pub fn place_label(&self, target: &mut Layout) {
        self.place_text(target, 0.20);
    }

    fn place_text(&self, target: &mut Layout, top: f32) {
        target
            .middle(self.x)
            .top_at(top)
            .fit_inside(self.column_width * 0.94, 0.042);
    }
}

impl Board {
    /// Lyric-only layouts still have a selected track when no mic is open.
    /// Keep the previous results until a new scoring session actually starts.
    pub fn start_vocals(
        &mut self,
        singers: &mut Singers,
        inputs: &Inputs,
        vocals: &VocalParts,
        voices: &Voices,
        output: &Output,
    ) -> std::io::Result<()> {
        if voices.visible.is_empty() || inputs.count() == 0 {
            return Ok(());
        }
        self.clear();
        singers.start_scoring(inputs, vocals, &voices.selected, output)
    }

    pub fn finish_vocals(&mut self, singers: &mut Singers) {
        singers.update_scoring(true);
        self.slide_in();
    }

    pub fn slide_in(&mut self) {
        let mut slide = Animation::new(f64::from(0.8f32), 2.);
        slide.set_target(0.);
        self.slide = Some(slide);
    }

    pub fn offset(&self) -> f32 {
        self.slide.as_ref().map_or(0., |s| s.get() as f32)
    }

    pub fn clear(&mut self) {
        self.rows.clear();
        self.next = 0;
    }

    pub fn collect(&mut self, singers: &mut Singers) {
        self.clear();
        for (score, color) in singers.finish() {
            self.singer(score, color);
        }
    }

    pub fn singer(&mut self, score: u32, color: StarColor) {
        if active(score, Category::Singing) {
            self.add(
                score,
                Category::Singing,
                "Vocals".into(),
                "vocals",
                StarColor { a: 1., ..color },
            );
        }
    }

    pub fn collect_band(
        &mut self,
        painter: &crate::graph::types::Painter,
        band: &mut crate::sing::Band,
    ) -> crate::graph::AssetResult<()> {
        band.views
            .retain(|view| active(view.score(), Category::Band));
        for view in &band.views {
            self.instrument(
                view.score(),
                view.device(),
                crate::encoding::map_case(
                    view.mode_name().as_bytes(),
                    crate::encoding::types::Mapping::Title,
                )?,
                &painter.translate(view.track())?,
            );
        }
        Ok(())
    }

    pub fn instrument(&mut self, score: u32, device: DevType, track: String, label: &str) {
        let category = match device {
            DevType::VOCALS => Category::Singing,
            DevType::DANCEPAD => Category::Dancing,
            _ => Category::Band,
        };
        if !active(score, category) {
            return;
        }
        let (r, g, b) = match label {
            "Drums" => (0.1, 0.1, 0.1),
            "Bass" => (0.5, 0.3, 0.1),
            _ => (1., 0., 0.),
        };
        self.add(score, category, track, label, StarColor { r, g, b, a: 1. });
    }

    fn add(
        &mut self,
        score: u32,
        category: Category,
        track: String,
        label: &str,
        color: StarColor,
    ) {
        self.rows.push(Placement {
            score,
            category,
            track,
            label: label.into(),
            color,
            text: score.to_string(),
            bar: Default::default(),
        });
    }

    pub fn rank(&mut self) -> Award {
        // A tie goes to the first performer in microphone / join order.
        self.rows.sort_by_key(|row| Reverse(row.score));
        let count = self.rows.len();
        for (index, row) in self.rows.iter_mut().enumerate() {
            row.bar = bar(row.score, index, count);
        }
        award(self.rows.first().map(|row| (row.category, row.score)))
    }

    pub fn rows(&self) -> &[Placement] {
        &self.rows[self.next..]
    }

    pub fn advance(&mut self) {
        if self.next < self.rows.len() {
            self.next += 1;
        }
    }
}

impl Placement {
    pub fn eligible(
        &self,
        history: &History,
        song: u32,
        level: u16,
        minimum: u32,
    ) -> Result<bool, String> {
        history.qualifies(self.score, song, level, &self.track, minimum)
    }

    /// Check the cutoff again at entry time. An earlier player may have
    /// taken the last qualifying place since the results were displayed.
    pub fn record(
        &self,
        history: &mut History,
        player: u32,
        song: u32,
        level: u16,
        minimum: u32,
    ) -> Result<(), String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let timestamp = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(age) => age.as_secs() as i64,
            Err(error) => -(error.duration().as_secs() as i64),
        };
        history.insert(
            Entry {
                player,
                song,
                level,
                timestamp,
                track: self.track.clone(),
                score: self.score,
            },
            minimum,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;

    #[test]
    fn score_slide_restarts_on_open_and_survives_collecting_the_rows() {
        let mut board = board();
        WALL.set(0);
        board.slide_in();
        assert_eq!(board.offset(), 0.8);
        WALL.set(200_000_000);
        board.clear();
        assert_eq!(board.offset(), (f64::from(0.8f32) - 0.4) as f32);
        WALL.set(500_000_000);
        assert_eq!(board.offset(), 0.);
        board.slide_in();
        assert_eq!(board.offset(), 0.8);
    }
}
