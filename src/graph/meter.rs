//! The song timer slides its texture into view. The score and microphone
//! meters reveal a fixed texture from the bottom up.
use super::types::{DrawState, Painter, ProgressBar};
use crate::textures::types::{Direction, Gauge, Layout, Quad, Uv};

const TIMER: Gauge = Gauge {
    direction: Direction::Horizontal,
    begin: 0.01,
    end: 0.01,
    sliding: true,
};
const SCORE: Gauge = Gauge {
    direction: Direction::Vertical,
    begin: 0.,
    end: 0.,
    sliding: false,
};
const MICROPHONE: Gauge = Gauge {
    begin: 0.136,
    end: 0.023,
    ..SCORE
};

fn foreground(
    gauge: Gauge,
    mut area: Layout,
    height: f32,
    value: f32,
    ready: bool,
) -> Result<Option<Quad>, &'static str> {
    if !ready {
        return Ok(None);
    }
    let fill = gauge.fill(value, area.width, area.height)?;
    area.shift(fill.x, fill.y);
    Ok(Some(area.quad(height, fill.uv, true, &[])))
}

pub(crate) fn song_progress(painter: &Painter) -> crate::graph::AssetResult<ProgressBar> {
    ProgressBar::load(painter, "sing_progressbg.svg", "sing_progressfg.svg", TIMER)
}

pub(crate) fn score_progress(painter: &Painter) -> crate::graph::AssetResult<ProgressBar> {
    ProgressBar::load(painter, "score_bar_bg.svg", "score_bar_fg.svg", SCORE)
}

impl ProgressBar {
    pub(crate) fn microphone(painter: &Painter) -> crate::graph::AssetResult<Self> {
        Self::load(painter, "vumeter_bg.svg", "vumeter_fg.svg", MICROPHONE)
    }

    fn load(
        painter: &Painter,
        background: &str,
        fill: &str,
        gauge: Gauge,
    ) -> crate::graph::AssetResult<Self> {
        let bg = painter.image(background)?;
        let bar = painter.image(fill)?;
        Ok(Self {
            dimensions: painter.area(&bg),
            gauge,
            bar,
            bg,
        })
    }

    pub(crate) fn paint(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        value: f32,
        ready: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Bars inherit the current blend mode. Only ordinary images set their own.
        let height = painter.screen_height();
        let background = self.dimensions.quad(height, Uv::FULL, false, &[]);
        painter.paint_quad(window, &self.bg, &background)?;
        if let Some(fill) = foreground(self.gauge, self.dimensions, height, value, ready)? {
            painter.paint_quad(window, &self.bar, &fill)?;
        }
        // The asynchronous upload can change the aspect ratio between frames.
        self.dimensions = painter.area(&self.bg);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::textures::rectangle;

    #[test]
    fn only_a_known_duration_draws_the_sliding_end_cap() {
        let area = rectangle(0., 0., 1., 0.1);
        assert!(
            foreground(TIMER, area, 1., f32::NAN, false)
                .unwrap()
                .is_none()
        );
        let cap = foreground(TIMER, area, 1., 0., true).unwrap().unwrap();
        assert_eq!(cap.vertices[0].uv, [0.99, 0.]);
        assert!((cap.vertices[0].position[0] + 0.49).abs() < 1e-6);
        assert!((cap.vertices[1].position[0] + 0.48).abs() < 1e-6);
    }

    #[test]
    fn microphone_artwork_has_margins_and_score_artwork_has_none() {
        let area = rectangle(0., 0., 0.2, 1.);
        let mic = foreground(MICROPHONE, area, 1., 1., true).unwrap().unwrap();
        assert!((mic.vertices[0].uv[1] - 0.023).abs() < 1e-6);
        assert!((mic.vertices[2].uv[1] - 0.864).abs() < 1e-6);
        let score = foreground(SCORE, area, 1., 0.75, true).unwrap().unwrap();
        assert_eq!(score.vertices[0].uv[1], 0.25);
        assert_eq!(score.vertices[2].uv[1], 1.);
    }
}
