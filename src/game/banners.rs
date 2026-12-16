//! A dialog has its own slide clock. Flash text and the loading indicator
//! share the fade clock and are painted underneath any open dialog.
use super::{Animation, ffi::*};
use crate::graph::Image;
use crate::{
    graph::ffi::{DrawState, Label, Painter},
    textures::ffi::Vertex,
    vocals::ffi::StarColor,
};
use std::cell::RefCell;

/// A replacement dialog starts its own slide once its assets have loaded.
/// The separate desktop timeout still runs from the original dialog request.
pub struct Notification {
    slide: Animation,
    phase: Phase,
}

enum Phase {
    Enter,
    Hold,
    Leave,
}

pub fn notification() -> Box<Notification> {
    let slide = Animation::new(0.0, 1.0);
    slide.value.set(1.0);
    Box::new(Notification {
        slide,
        phase: Phase::Enter,
    })
}

impl Notification {
    pub fn layout(&mut self) -> DialogLayout {
        let offset = match self.phase {
            Phase::Enter => {
                let position = (1.0 - (1.0 - self.slide.get())) as f32;
                // The original samples the clock again for the transition.
                if self.slide.get() == 0.0 {
                    self.phase = Phase::Hold;
                    self.slide.value.set(6.0);
                }
                position
            }
            Phase::Hold => {
                if self.slide.get() == 0.0 {
                    self.phase = Phase::Leave;
                    self.slide.value.set(1.0);
                }
                0.0
            }
            Phase::Leave => (1.0 - self.slide.get()) as f32,
        };
        DialogLayout {
            height: 0.15,
            right: 0.5,
            top: -0.10 + 0.11 - offset,
            text_right: 0.35,
            text_top: 0.08 - 0.10 + 0.11 - offset,
        }
    }
}

struct Dialog {
    text: Vec<u8>,
    motion: Box<Notification>,
    label: Label,
    image: Image,
}

// Shared by the active screen and nested loading frames. No borrow
// of the text, panel or label survives the operation that uses it.
pub struct Banners {
    panel: RefCell<Option<Dialog>>,
    overlay: RefCell<Overlay>,
}

pub struct BannerArt {
    brand: Image,
    message: RefCell<Label>,
}

pub(super) struct Overlay {
    text: Vec<u8>,
    progress: f32,
    markers: Vec<Vertex>,
    popup: Animation,
    fade_in: f64,
    fade_out: f64,
    logo: Animation,
    dialog: Animation,
}

pub fn banners() -> Box<Banners> {
    Box::new(Banners {
        panel: RefCell::new(None),
        overlay: RefCell::new(Overlay::new()),
    })
}

#[cfg(feature = "desktop-sdl")]
pub(super) fn banner_art(painter: &Painter) -> crate::graph::AssetResult<Box<BannerArt>> {
    let mut message = painter.themed("message_text.svg")?;
    let brand = painter.image("logo.svg")?;
    message.dimensions.centered(0., -0.05);
    Ok(Box::new(BannerArt {
        brand,
        message: RefCell::new(message),
    }))
}

impl Overlay {
    pub(super) fn new() -> Self {
        Self {
            text: Vec::new(),
            progress: 0.0,
            markers: Vec::with_capacity(21 * 6),
            popup: Animation::new(0.0, 1.0),
            fade_in: 0.0,
            fade_out: 0.0,
            logo: Animation::new(0.0, 0.5),
            dialog: Animation::new(0.0, 1.0),
        }
    }

    fn notice(&mut self, text: &[u8]) {
        self.flash_message(text, 0.5, 1.5, 1.);
    }

    fn join_hint(&mut self, text: &str) {
        self.flash_message(text.as_bytes(), 0., 0.1, 0.1);
    }

    fn flash_message(&mut self, text: &[u8], fade_in: f32, hold: f32, fade_out: f32) {
        self.text.clear();
        self.text.extend_from_slice(text);
        self.flash(fade_in, hold, fade_out);
    }

    pub fn load_message(&mut self, message: &str, progress: f32) {
        self.text = self.loading(message, progress).into_bytes();
        self.flash(0., 0.5, 0.2);
    }

    pub fn show_logo(&mut self, show: bool) {
        self.logo.target = f64::from(show);
    }
    pub fn logo_y(&self) -> f32 {
        let x = self.logo.get().clamp(0.0, 1.0);
        -0.1 + 0.11 * (x * x * (3.0 - 2.0 * x)) as f32
    }

    pub fn loading(&mut self, message: &str, progress: f32) -> String {
        self.progress = progress;
        let bar = self.loading_bar();
        self.markers.clear();
        let r = bar.radius;
        for x in &bar.centers[..bar.count] {
            let square = crate::textures::solid(x - r, r, x + r, -r);
            crate::textures::append_quad(&mut self.markers, square.vertices);
        }
        format!("{message} {}%", (progress * 100.0).round() as i32)
    }

    pub fn loading_vertices(&self) -> &[Vertex] {
        &self.markers
    }

    pub fn loading_alpha(&self) -> f32 {
        (self.progress + 1.) * 0.5
    }

    pub fn loading_bar(&self) -> Loading {
        const WIDTH: f32 = 0.3;
        const SPACING: f32 = 0.01;
        const SIZE: f32 = (2.0 * WIDTH - 19.0 * SPACING) / 20.0;
        let mut bar = Loading {
            radius: SIZE / 2.0,
            alpha: self.loading_alpha(),
            ..Default::default()
        };
        // The native progress loop includes both endpoints.
        for (i, x) in bar.centers.iter_mut().enumerate() {
            if i as f32 <= self.progress * 20.0 {
                *x = -WIDTH + i as f32 * (SIZE + SPACING);
                bar.count += 1;
            }
        }
        bar
    }

    pub fn flash(&mut self, fade_in: f32, hold: f32, fade_out: f32) {
        self.fade_in = f64::from(fade_in);
        self.fade_out = f64::from(fade_out);
        self.popup.target = f64::from(fade_in + hold + fade_out);
        self.popup.value.set(0.0);
    }

    pub fn message(&mut self) -> Flash {
        let time = self.popup.get();
        if time == 0.0 {
            return Flash::default();
        }
        let remaining = self.popup.target - time;
        let alpha = if time <= self.fade_in {
            time / self.fade_in
        } else if time >= self.popup.target - self.fade_out {
            if time >= self.popup.target {
                self.popup.step(0.0);
            }
            if self.fade_out == 0.0 {
                0.0
            } else {
                remaining / self.fade_out
            }
        } else {
            1.0
        };
        Flash {
            visible: true,
            alpha: alpha as f32,
        }
    }

    pub fn dialog(&mut self) {
        self.dialog.value.set(10.0);
    }
    pub fn dialog_expired(&self) -> bool {
        self.dialog.get() == 0.0
    }
}

impl Banners {
    pub fn flash_option(
        &self,
        settings: &crate::settings::Registry,
        name: &str,
        labels: &Labels,
    ) -> Result<(), String> {
        let binding = settings.setting(name);
        let item = binding.get();
        let value = item.label(labels)?;
        let mut overlay = self.overlay.borrow_mut();
        overlay.text.clear();
        overlay.text.extend_from_slice(item.short_desc.as_bytes());
        overlay.text.extend_from_slice(b": ");
        overlay.text.extend_from_slice(&value);
        overlay.flash(0.5, 1.5, 1.);
        Ok(())
    }

    pub fn notice(&self, text: &[u8]) {
        self.overlay.borrow_mut().notice(text);
    }

    pub fn notice_text(&self, text: &str) {
        self.notice(text.as_bytes());
    }

    pub fn join_hint(&self, text: &str) {
        self.overlay.borrow_mut().join_hint(text);
    }

    pub fn load_message(&self, message: &str, progress: f32) {
        self.overlay.borrow_mut().load_message(message, progress);
    }

    pub fn show_logo(&self, show: bool) {
        self.overlay.borrow_mut().show_logo(show);
    }

    pub fn open_dialog(&self, painter: &Painter, text: &[u8]) -> crate::graph::AssetResult<()> {
        self.overlay.borrow_mut().dialog();
        *self.panel.borrow_mut() = Some(Dialog {
            text: text.to_vec(),
            image: painter.image("warning.svg")?,
            label: painter.themed("dialog_txt.svg")?,
            motion: notification(),
        });
        Ok(())
    }

    pub fn close_dialog(&self) -> bool {
        self.panel.take().is_some()
    }
    pub fn dialog_open(&self) -> bool {
        self.panel.borrow().is_some()
    }

    pub fn current_text(&mut self) -> &[u8] {
        &self.overlay.get_mut().text
    }

    pub fn draw(
        &self,
        art: &BannerArt,
        painter: &Painter,
        window: &mut DrawState,
        layer: Layer,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut overlay = self.overlay.borrow_mut();
        if layer != Layer::Notifications {
            let y = overlay.logo_y();
            let mut area = painter.area(&art.brand);
            area.fixed_height(0.1).left_at(-0.45).screen_top(y);
            painter.image_at(window, &art.brand, &area)?;
        }
        let flash = overlay.message();
        if flash.visible {
            painter.alpha(window, flash.alpha, |window| {
                art.message
                    .borrow_mut()
                    .draw_bytes(painter, window, &overlay.text)
            })?;
        }
        let mut panel = self.panel.borrow_mut();
        if let Some(dialog) = panel.as_mut() {
            let layout = dialog.motion.layout();
            let mut area = painter.area(&dialog.image);
            area.fixed_height(layout.height)
                .right_at(layout.right)
                .screen_top(layout.top);
            painter.image_at(window, &dialog.image, &area)?;
            dialog
                .label
                .dimensions
                .right_at(layout.text_right)
                .screen_top(layout.text_top);
            dialog.label.draw_bytes(painter, window, &dialog.text)?;
            if overlay.dialog_expired() {
                *panel = None;
            }
        }
        if layer == Layer::Loading {
            let color = StarColor {
                r: 0.2,
                g: 0.7,
                b: 0.7,
                a: overlay.loading_alpha(),
            };
            painter.tinted(window, color, |window| {
                painter.solid_triangles(window, overlay.loading_vertices())
            })?;
        }
        Ok(())
    }
}

#[test]
fn instrument_hint_replaces_a_normal_notice_with_a_short_fade() {
    let mut hud = Overlay::new();
    hud.notice(b"device\xff");
    assert_eq!(hud.text, b"device\xff");
    assert_eq!((hud.fade_in, hud.fade_out, hud.popup.target), (0.5, 1., 3.));
    hud.join_hint("Join");
    assert_eq!(hud.text, b"Join");
    assert_eq!(hud.fade_in, 0.);
    assert_eq!(hud.fade_out, f64::from(0.1_f32));
    assert_eq!(hud.popup.target, f64::from(0.2_f32));
}

#[test]
fn loading_replaces_flash_bytes_and_timing_without_altering_dialog_state() {
    let mut hud = Overlay::new();
    hud.flash_message(b"old\xff", 1., 2., 3.);
    assert_eq!(hud.text, b"old\xff");
    hud.load_message("Song", 0.125);
    assert_eq!(hud.text, b"Song 13%");
    assert_eq!(hud.fade_in, 0.);
    assert_eq!(hud.fade_out, f64::from(0.2f32));
    assert!(hud.dialog_expired());
}
