//! Shared instrument artwork. Sample the join clock after the arrows and
//! detail label are loaded and before creating the popup and menu.
use super::{BandSession, Overlay, ffi::*, participate};
use crate::graph::Image;
use crate::{
    display::{self, ffi::Layer},
    graph::{
        self, Text,
        ffi::{Counters, InstrumentMenuTheme, Label},
    },
    playback::Output,
    vocals::ffi::StarColor,
};

pub(crate) type DrawResult = Result<(), Box<dyn std::error::Error>>;

pub struct Artwork {
    pub(super) theme: InstrumentMenuTheme,
    pub(crate) popup: Box<Text>,
    pub(crate) ratings: graph::FeedbackLabels,
    pub(crate) detail: Label,
    pub(super) button: Image,
    pub(super) arrows: [Image; 4],
}

pub fn controls(painter: &Painter, output: &Output) -> crate::graph::AssetResult<Controls> {
    let button = painter.image("button.svg")?;
    let arrows = [
        painter.image("arrow_button_up.svg")?,
        painter.image("arrow_button_down.svg")?,
        painter.image("arrow_button_left.svg")?,
        painter.image("arrow_button_right.svg")?,
    ];
    let detail = painter.themed("sing_timetxt.svg")?;
    let player = participate(output.position());
    let ratings = graph::popup_text(painter)?;
    let popup = ratings.new_text();
    let theme = graph::instrument_menu_theme(painter)?;
    Ok(Controls {
        player,
        art: Box::new(Artwork {
            theme,
            popup,
            ratings,
            detail,
            arrows,
            button,
        }),
    })
}

impl Artwork {
    pub fn band_info(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        session: &mut BandSession,
        overlay: &mut Overlay,
        counters: &mut Counters,
        frame: BandInfo,
    ) -> DrawResult {
        if !frame.menu {
            let depth = display::translation(0., 0., -0.5);
            painter.transformed(window, Layer::Model, &depth, |window| -> DrawResult {
                let rows = session.counters(overlay.neck_width());
                for (target, row) in [&mut counters.score, &mut counters.streak]
                    .into_iter()
                    .zip(rows)
                {
                    let [r, g, b, a] = row.color.channels;
                    painter.tinted(window, StarColor { r, g, b, a }, |window| -> DrawResult {
                        target.prepare(painter, &row.text)?;
                        target
                            .area()
                            .middle(row.x)
                            .fixed_height(row.height)
                            .screen_bottom(row.bottom);
                        target.draw_simple(painter, window)?;
                        Ok(())
                    })?;
                }
                Ok(())
            })?;
        }
        let hint = session.hint(frame.time);
        painter.alpha(window, hint.alpha, |window| -> DrawResult {
            if !hint.label.is_empty() {
                self.detail.dimensions.screen_bottom(-0.02).middle(hint.x);
                self.detail.draw_bytes(
                    painter,
                    window,
                    painter.translate(hint.label)?.as_bytes(),
                )?;
            }
            Ok(())
        })?;
        overlay.paint_popups(painter, window, self)?;
        session.record_draw(frame.time);
        Ok(())
    }
}
