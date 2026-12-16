//! End-of-song results share the ordered board with player selection.
use super::{
    Board,
    ffi::{Award, Placement},
};
use crate::{
    display::{self, ffi::Layer},
    graph::{
        self, Text,
        ffi::{Label, Painter, ProgressBar, Texture, Window},
    },
    playback::Singers,
    sing::Band,
};
use cxx::SharedPtr;
use std::pin::Pin;

pub struct ScorePanel {
    rank: Label,
    text: Box<Text>,
    bar: ProgressBar,
    background: SharedPtr<Texture>,
    caption: String,
}

pub fn score_panel(painter: &Painter) -> crate::graph::AssetResult<Box<ScorePanel>> {
    let background = painter.image("score_window.svg")?;
    let bar = graph::score_progress(painter)?;
    let text = graph::result_text(painter)?;
    let rank = graph::load_label(painter, "score_rank.svg", 1.)?;
    Ok(Box::new(ScorePanel {
        background,
        bar,
        text,
        rank,
        caption: String::new(),
    }))
}

impl ScorePanel {
    pub fn grade(
        &mut self,
        painter: &Painter,
        board: &mut Board,
        singers: &mut Singers,
        band: &mut Band,
    ) -> Result<(), cxx::Exception> {
        board.collect(singers);
        board.collect_band(painter, band)?;
        self.caption = painter.translate(board.rank().caption())?;
        Ok(())
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        board: &Board,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let slide = display::translation(0., board.offset(), 0.);
        painter.transformed(window, Layer::Model, &slide, |mut window| {
            let mut area = painter.area(&self.background);
            painter.image_at(window.as_mut(), &self.background, area.centered(0., 0.))?;
            for row in board.rows() {
                let color = &row.color;
                let tint = display::diagonal(color.r, color.g, color.b, 1.);
                painter.transformed(window.as_mut(), Layer::Color, &tint, |window| {
                    self.draw_row(painter, window, row)
                })?;
            }
            self.rank
                .draw_bytes(painter, window, self.caption.as_bytes())?;
            Ok(())
        })
    }

    fn draw_row(
        &mut self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        row: &Placement,
    ) -> Result<(), Box<dyn std::error::Error>> {
        row.bar.place_bar(&mut self.bar.dimensions);
        self.bar
            .paint(painter, window.as_mut(), row.bar.fraction, true)?;
        self.text.prepare(painter, row.text.as_bytes())?;
        row.bar.place_score(self.text.area());
        self.text.draw_simple(painter, window.as_mut())?;
        self.text.prepare(painter, row.label.as_bytes())?;
        row.bar.place_label(self.text.area());
        self.text.draw_simple(painter, window)?;
        Ok(())
    }
}

impl Award {
    fn caption(self) -> &'static str {
        match self {
            Self::NoPlayer => "No player!",
            Self::HitSinger => "Hit singer",
            Self::LeadSinger => "Lead singer",
            Self::Maniac => "Maniac",
            Self::Hoofer => "Hoofer",
            Self::Virtuoso => "Virtuoso",
            Self::Rocker => "Rocker",
            Self::RisingStar => "Rising star",
            Self::Amateur => "Amateur",
            Self::Loser => "Loser",
            Self::ToneDeaf => "Tone deaf",
        }
    }
}

#[test]
fn category_and_score_pick_the_original_translation_keys() {
    use super::{award, ffi::Category};
    assert_eq!(award(None).caption(), "No player!");
    for (points, expected) in [
        (8001, ["Hit singer", "Maniac", "Virtuoso"]),
        (8000, ["Lead singer", "Hoofer", "Rocker"]),
        (6000, ["Rising star"; 3]),
        (4000, ["Amateur"; 3]),
        (2000, ["Tone deaf", "Loser", "Tone deaf"]),
    ] {
        assert_eq!(
            [Category::Singing, Category::Dancing, Category::Band]
                .map(|category| award(Some((category, points))).caption()),
            expected
        );
    }
}
