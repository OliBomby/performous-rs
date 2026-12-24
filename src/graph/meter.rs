//! The song timer slides its texture into view. The score and microphone
//! meters reveal a fixed texture from the bottom up.
use super::types::{DrawState, Painter, ProgressBar};
use crate::textures::types::{Blend, Direction, Gauge, Layout, Quad, Uv};

const TIMER_FILL: &str = "sing_progressfg.svg";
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

// A theme can supply a white mask and request a contrast ratio instead of
// painting the foreground as authored. Two gain passes allow ratios up to 4.
fn fill_contrast(svg: &str) -> Option<f32> {
    let doc = crate::xml::parse(svg, 100_000).ok()?;
    let ratio = doc
        .root_element()
        .attribute("data-contrast")?
        .parse::<f32>()
        .ok()?;
    (1.0 < ratio && ratio <= 4.0).then_some(ratio)
}

pub(crate) fn song_progress(painter: &Painter) -> crate::graph::AssetResult<ProgressBar> {
    ProgressBar::load(painter, "sing_progressbg.svg", TIMER_FILL, TIMER)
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
        let path = painter.theme_path(fill)?;
        let bar = painter.open_image(&path)?;
        let contrast = if fill == TIMER_FILL {
            crate::xml::read_document(crate::library::native_path(&path)?)
                .ok()
                .and_then(|svg| fill_contrast(&svg))
        } else {
            None
        };
        Ok(Self {
            dimensions: painter.area(&bg),
            gauge,
            bar,
            bg,
            contrast,
        })
    }

    pub(crate) fn paint(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        value: f32,
        ready: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // The caller sets the blend mode for the track and ordinary fills.
        let height = painter.screen_height();
        let background = self.dimensions.quad(height, Uv::FULL, false, &[]);
        painter.paint_quad(window, &self.bg, &background)?;
        if let Some(fill) = foreground(self.gauge, self.dimensions, height, value, ready)? {
            if let Some(ratio) = self.contrast {
                let result = self.paint_contrast(painter, window, &fill, ratio);
                painter.blend(window, Blend::Premultiplied);
                result?;
            } else {
                painter.paint_quad(window, &self.bar, &fill)?;
            }
        }
        // The asynchronous upload can change the aspect ratio between frames.
        self.dimensions = painter.area(&self.bg);
        Ok(())
    }

    fn paint_contrast(
        &self,
        painter: &Painter,
        window: &mut DrawState,
        fill: &Quad,
        ratio: f32,
    ) -> std::io::Result<()> {
        // In linear light, L_fill = ratio * (L_track + 0.05) - 0.05.
        // DST_COLOR, ONE scales the track by (1 + source). Split the
        // gain across two passes to keep the source within [0, 1].
        painter.blend(window, Blend::ModulateAdd);
        painter.alpha(window, ratio.sqrt() - 1., |window| {
            painter.paint_quad(window, &self.bar, fill)?;
            painter.paint_quad(window, &self.bar, fill)
        })?;
        painter.blend(window, Blend::Additive);
        painter.alpha(window, 0.05 * (ratio - 1.), |window| {
            painter.paint_quad(window, &self.bar, fill)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::textures::rectangle;

    #[test]
    fn only_timer_masks_with_a_supported_ratio_use_adaptive_contrast() {
        let default = include_str!("../../data/themes/default/sing_progressfg.svg");
        assert_eq!(fill_contrast(default), Some(2.68));
        for svg in [
            include_str!("../../data/themes/performous+ (Black)/sing_progressfg.svg"),
            include_str!("../../data/themes/performous+ (Colors)/sing_progressfg.svg"),
            r#"<svg data-contrast="NaN"/>"#,
            r#"<svg data-contrast="0.5"/>"#,
            r#"<svg data-contrast="5"/>"#,
        ] {
            assert_eq!(fill_contrast(svg), None);
        }
    }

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
