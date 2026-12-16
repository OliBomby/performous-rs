//! Practice meters follow input order. Reuse the same analysis buffer for
//! each microphone and draw the strongest pitch after the last meter.
use super::Practice;
use crate::graph::Image;
use crate::{
    graph::ffi::{Label, Painter, ProgressBar, Window},
    input::Router,
    playback::Inputs,
};
use std::pin::Pin;

struct Theme {
    bg: Image,
    note: Image,
    sharp: Image,
    caption: Label,
}

#[derive(Default)]
pub struct PracticePanel {
    theme: Option<Theme>,
    meters: Vec<ProgressBar>,
    frame: Practice,
}

pub fn practice_panel() -> Box<PracticePanel> {
    Box::default()
}

impl PracticePanel {
    pub fn start(
        &mut self,
        audio: &crate::devices::Session,
        painter: &Painter,
        router: &mut Router,
    ) -> crate::graph::AssetResult<()> {
        audio.theme_music(painter.settings(), "practice.ogg", false)?;
        for _ in 0..audio.inputs().count() {
            self.meters.push(ProgressBar::microphone(painter)?);
        }
        self.reload(painter)?;
        router.enable_devices(true);
        Ok(())
    }

    pub fn reload(&mut self, painter: &Painter) -> crate::graph::AssetResult<()> {
        self.theme = Some(Theme {
            bg: painter.image("practice_bg.svg")?,
            note: painter.image("practice_note.svg")?,
            sharp: painter.image("practice_sharp.svg")?,
            caption: painter.themed("practice_txt.svg")?,
        });
        Ok(())
    }

    pub fn leave(&mut self, router: &mut Router) {
        router.enable_devices(false);
        self.meters.clear();
        self.theme = None;
    }

    pub fn draw(
        &mut self,
        inputs: &Inputs,
        mut window: Pin<&mut Window>,
        painter: &Painter,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(theme) = &mut self.theme else {
            return Ok(());
        };
        painter.image_at(window.as_mut(), &theme.bg, &painter.area(&theme.bg))?;
        let mut note = painter.area(&theme.note);
        let mut sharp = painter.area(&theme.sharp);
        note.fixed_height(0.03);
        sharp.fixed_height(0.09);
        let count = inputs.count().min(self.meters.len());
        let frame = &mut self.frame;
        for (index, meter) in self.meters[..count].iter_mut().enumerate() {
            inputs.mic(index).practice(index, frame);
            meter
                .dimensions
                .screen_bottom(0.)
                .left_at(frame.meter_left)
                .fixed_width(0.04);
            meter.paint(painter, window.as_mut(), frame.level, true)?;
            for (accidental, x, y) in frame.glyphs() {
                let (area, image) = if accidental {
                    (&mut sharp, &theme.sharp)
                } else {
                    (&mut note, &theme.note)
                };
                position(area, accidental, x, y);
                painter.image_at(window.as_mut(), image, area)?;
            }
        }
        if count != 0 && frame.frequency > 0. {
            theme
                .caption
                .draw_bytes(painter, window, frame.caption().as_bytes())?;
        }
        Ok(())
    }
}

impl Practice {
    fn glyphs(&self) -> impl Iterator<Item = (bool, f32, f32)> + '_ {
        self.notes.iter().flat_map(|note| {
            std::iter::once((false, note.x, note.y))
                .chain(note.sharp.then_some((true, note.x, note.y)))
        })
    }
}

#[test]
fn sharp_is_painted_above_its_note_before_the_next_pitch() {
    use super::PracticeNote;
    let frame = Practice {
        notes: vec![
            PracticeNote {
                x: 0.1,
                y: 0.2,
                sharp: true,
            },
            PracticeNote {
                x: 0.3,
                y: 0.4,
                sharp: false,
            },
        ],
        ..Default::default()
    };
    assert_eq!(
        frame.glyphs().collect::<Vec<_>>(),
        [(false, 0.1, 0.2), (true, 0.1, 0.2), (false, 0.3, 0.4)]
    );
}

fn position(layout: &mut crate::textures::ffi::Layout, sharp: bool, x: f32, y: f32) {
    if sharp {
        layout.right_at(x);
    } else {
        layout.left_at(x);
    }
    layout.center(y);
}

#[test]
fn sharp_and_note_touch_at_opposite_edges() {
    let mut note = crate::textures::layout(0.5);
    let mut sharp = crate::textures::layout(0.3);
    note.fixed_height(0.03);
    sharp.fixed_height(0.09);
    position(&mut note, false, 0.125, -0.5);
    position(&mut sharp, true, 0.125, -0.5);
    assert_eq!(note.left(), 0.125);
    assert_eq!(sharp.right_edge(), note.left());
    assert_eq!(note.y, sharp.y);
}
