//! Keep each animation on the desktop clock. Read the next clock only
//! after the host has drawn the preceding popup, including its text upload.
use super::{
    Artwork,
    art::DrawResult,
    popup,
    types::{DrawState, Painter, Participation, Popup},
};
use crate::{
    animation::Animation,
    display::{self, types::Layer},
    vocals::types::StarColor,
};

struct Notice {
    message: String,
    info: String,
    color: [f32; 3],
    frame: Popup,
}

struct Entry {
    clock: Animation,
    notice: Notice,
}

pub struct Overlay {
    center: Animation,
    width: Animation,
    messages: Vec<Entry>,
}

pub fn overlay() -> Box<Overlay> {
    Box::new(Overlay {
        center: Animation::new(0., 0.2),
        width: Animation::new(0.5, 0.4),
        messages: Vec::new(),
    })
}

impl Overlay {
    pub fn position(&mut self, center: f32, width: f32) {
        self.center.target = f64::from(center);
        self.width.target = f64::from(width);
    }

    pub fn center(&self) -> f32 {
        self.center.get() as f32
    }

    pub fn width(&self) -> f64 {
        self.width.get()
    }

    pub fn neck_width(&self) -> f32 {
        self.width().min(0.5) as f32
    }

    fn push(&mut self, message: String, color: [f32; 3], speed: f32, info: String) {
        let mut clock = Animation::new(0., f64::from(speed));
        clock.target = 1.;
        self.messages.push(Entry {
            clock,
            notice: Notice {
                message,
                info,
                color,
                frame: popup(0.),
            },
        });
    }

    pub fn countdown(&mut self, player: &mut Participation, time: f64, first_note: f64) {
        let text = player.count(time, first_note);
        if !text.is_empty() {
            self.push(text.into(), [0., 0., 1.], 2., String::new());
        }
    }

    pub fn stopped(&mut self, message: String) {
        self.push(message, [1., 0.8, 0.], 2., String::new());
    }

    pub fn streak(&mut self, count: u32, label: &str) {
        self.push(format!("{count}\n{label}"), [1., 0., 0.], 1., String::new());
    }

    pub fn solo(&mut self, percent: u32) {
        self.push(format!("{percent} %"), [0., 0.8, 0.], 1., String::new());
    }

    pub fn power(&mut self, message: String, info: String) {
        self.push(message, [0.3, 0., 1.], 0.666, info);
    }

    /// Advance each clock only after finishing the previous text upload.
    pub(crate) fn paint_popups(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut Artwork,
    ) -> DrawResult {
        let mut index = 0;
        while let Some(row) = self.next_popup(index).first() {
            let [r, g, b] = row.color;
            let color = StarColor {
                r,
                g,
                b,
                a: row.frame.alpha,
            };
            painter.tinted(window, color, |window| -> DrawResult {
                art.popup.prepare(painter, row.message.as_bytes())?;
                let depth = display::translation(0., 0., row.frame.depth);
                painter.transformed(window, Layer::Model, &depth, |window| {
                    art.popup.area().centered(0., row.frame.y).stretch(0.2, 0.2);
                    art.popup.draw_simple(painter, window)
                })?;
                if !row.info.is_empty() {
                    art.detail.dimensions.screen_bottom(-0.02).middle(-0.12);
                    art.detail
                        .draw_bytes(painter, window, row.info.as_bytes())?;
                }
                Ok(())
            })?;
            index += 1;
        }
        Ok(())
    }

    /// A fully faded row gets one final draw before it is retired.
    fn next_popup(&mut self, index: usize) -> &[Notice] {
        if let Some(previous) = index.checked_sub(1).and_then(|i| self.messages.get_mut(i))
            && previous.notice.frame.reverse
        {
            previous.clock.step(0.);
        }
        while let Some(entry) = self.messages.get(index) {
            let progress = entry.clock.get();
            if progress > 0. {
                let notice = &mut self.messages[index].notice;
                notice.frame = popup(progress);
                return std::slice::from_ref(notice);
            }
            self.messages.remove(index);
        }
        &[]
    }
}
impl super::types::Counter {
    pub(crate) fn set(
        &mut self,
        text: std::fmt::Arguments<'_>,
        x: f32,
        bottom: f32,
        height: f32,
        color: [f32; 4],
    ) {
        use std::io::Write;
        self.text.clear();
        self.text.write_fmt(text).expect("format counter into Vec");
        self.x = x;
        self.bottom = bottom;
        self.height = height;
        self.color.channels = color;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{animation::WALL, instrument::participate};

    #[test]
    fn overlapping_messages_keep_order_and_draw_the_last_frame_before_removal() {
        WALL.set(0);
        let mut messages = overlay();
        messages.stopped("STOP!".into());
        messages.streak(50, "Racha");
        messages.solo(94);
        messages.power("Activated".into(), "Mistakes ignored".into());
        WALL.set(500_000_000);
        let stop = &messages.next_popup(0)[0];
        assert_eq!(stop.message, "STOP!");
        assert_eq!(stop.frame.alpha, 0.);
        let streak = &messages.next_popup(1)[0];
        assert_eq!(streak.message, "50\nRacha");
        assert_eq!(streak.frame.alpha, 0.5);
        assert_eq!(messages.next_popup(2)[0].message, "94 %");
        let bonus = &messages.next_popup(3)[0];
        assert_eq!(bonus.info, "Mistakes ignored");
        assert_eq!(bonus.frame.alpha, 1.0 - 0.666f32 / 2.);
        assert!(messages.next_popup(4).is_empty());

        WALL.set(1_000_000_000);
        assert_eq!(messages.next_popup(0)[0].message, "50\nRacha");
        assert_eq!(messages.next_popup(1)[0].message, "94 %");
        assert_eq!(messages.next_popup(2)[0].message, "Activated");
        assert!(messages.next_popup(3).is_empty());
        WALL.set(1_600_000_000);
        assert_eq!(messages.next_popup(0)[0].message, "Activated");
        assert!(messages.next_popup(1).is_empty());
        assert!(messages.next_popup(0).is_empty());
    }

    #[test]
    fn zero_elapsed_messages_expire_and_countdown_keeps_its_own_clock() {
        WALL.set(0);
        let mut messages = overlay();
        let mut player = participate(-1.);
        messages.stopped("STOP!".into());
        assert!(messages.next_popup(0).is_empty());
        messages.countdown(&mut player, 1., 5.);
        messages.countdown(&mut player, 1.1, 5.);
        WALL.set(250_000_000);
        let first = &messages.next_popup(0)[0];
        assert_eq!(first.message, "- 3 -");
        assert_eq!(first.color, [0., 0., 1.]);
        assert_eq!(first.frame.alpha, 0.5);
        assert!(messages.next_popup(1).is_empty());
    }
}

#[test]
fn lane_center_and_width_move_independently_on_read() {
    use crate::animation::WALL;
    WALL.set(0);
    let mut lane = overlay();
    lane.position(-0.3, 0.8);
    WALL.set(500_000_000);
    assert_eq!(lane.center(), -0.1);
    assert_eq!(lane.width(), 0.7);
    assert_eq!(lane.neck_width(), 0.5);
    WALL.set(1_500_000_000);
    lane.position(0.4, 0.25);
    assert_eq!(lane.center(), 0.1);
    assert_eq!(lane.width(), 0.7 - 0.4);
    WALL.set(1_750_000_000);
    assert_eq!(lane.neck_width(), 0.25);
}

#[test]
fn the_band_pads_scores_and_dance_keeps_the_short_decimal_label() {
    let mut band = super::band_session(false, false, false);
    let counters = band.counters(0.5);
    assert_eq!(counters[0].text, b"0000");
    assert_eq!(counters[1].text, b"0/0");
    assert_eq!(counters[0].x, -0.265);
    assert_eq!(counters[1].height, 0.075 * 0.75);
    assert_eq!(band.hint(-0.25).alpha, 1.5);
    let mut dance = crate::dance::session(&crate::charts::cached_dance());
    let counters = dance.counters(0.5);
    assert_eq!(counters[0].text, b"0");
    assert_eq!(counters[1].text, b"0/0");
    assert_eq!(counters[0].x, 0.16);
    assert_eq!(counters[1].bottom, -0.32);
}
