//! Popups measure this frame's captions for the next frame's backdrop.
use super::types::Caption;
use crate::{
    graph::{
        self,
        types::{DrawState, InstrumentMenuTheme, Painter, Texture},
    },
    textures::layout,
    vocals::types::StarColor,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub struct Popup {
    width: f32,
    theme: Option<InstrumentMenuTheme>,
}

impl Popup {
    pub(crate) fn reload(&mut self, painter: &Painter) -> Result<()> {
        self.theme = Some(graph::instrument_menu_theme(painter)?);
        Ok(())
    }

    pub fn clear(&mut self) {
        // The last measured width survives screen exits and graphics reloads.
        self.theme = None;
    }

    pub(crate) fn grid<'a>(
        &'a mut self,
        painter: &'a Painter,
        window: &'a mut DrawState,
        player: Option<&'a Texture>,
    ) -> Result<Display<'a>> {
        Ok(Display {
            painter,
            window,
            player,
            theme: self.theme.as_mut().ok_or("Missing menu theme")?,
        })
    }

    pub fn titles(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        titles: &[String],
        selected: usize,
    ) -> Result<()> {
        let labels = titles.iter().map(|title| (title.as_str(), None));
        self.draw(painter, window, None, labels, selected, ("", -0.12))
    }

    pub(crate) fn captions(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        captions: &[Caption],
        selected: usize,
    ) -> Result<()> {
        let Some(current) = captions.get(selected) else {
            return Ok(());
        };
        let labels = captions.iter().map(|row| (row.name.as_str(), None));
        self.draw(
            painter,
            window,
            None,
            labels,
            selected,
            (&current.comment, -0.12),
        )
    }

    pub(crate) fn draw<'a>(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        player: Option<&Texture>,
        labels: impl ExactSizeIterator<Item = (&'a str, Option<StarColor>)>,
        selected: usize,
        hint: (&str, f32),
    ) -> Result<()> {
        let theme = self.theme.as_mut().ok_or("Missing menu theme")?;
        let mut surface = Display {
            painter,
            window,
            theme,
            player,
        };
        self.width = paint(&mut surface, self.width, labels, selected, hint.0, hint.1)?;
        Ok(())
    }
}

pub(crate) struct Display<'a> {
    painter: &'a Painter,
    window: &'a mut DrawState,
    theme: &'a mut InstrumentMenuTheme,
    player: Option<&'a Texture>,
}

impl Display<'_> {
    pub(crate) fn grid_backdrop(&mut self, width: f32, height: f32) -> Result<()> {
        self.backdrop(width, height)
    }

    pub(crate) fn option_width(&mut self, name: &str) -> Result<f32> {
        let bytes = name.as_bytes();
        let label = self.theme.options.option(self.painter, bytes)?;
        Ok(label.label_size(self.painter, bytes)?.width)
    }

    pub(crate) fn grid_label(
        &mut self,
        caption: &str,
        selected: bool,
        center: (f32, f32),
        size: (f32, f32),
        icons: &[(StarColor, bool)],
    ) -> Result<()> {
        let (x, y) = center;
        let (width, height) = size;
        let bytes = caption.as_bytes();
        let label = if selected {
            &mut self.theme.option_selected.text
        } else {
            self.theme.options.option(self.painter, bytes)?
        };
        let mut slot = layout(0.);
        slot.centered(x, y).stretch(width, height);
        let measured = label.fitted_label(self.painter, self.window, bytes, &slot)?;
        // A shared part divides one icon's space without moving the label.
        let icon = height / icons.len().max(1) as f32;
        for (i, &(color, active)) in icons.iter().enumerate() {
            let player = self.player.ok_or("Missing menu player icon")?;
            let mut area = self.painter.area(player);
            area.right_at(x - measured * 0.5 - icon * i as f32)
                .fixed_height(if selected && !active {
                    icon * 0.68
                } else {
                    icon
                })
                .center(y);
            self.painter.tinted(self.window, color, |window| {
                self.painter.image_at(window, player, &area)
            })?;
        }
        Ok(())
    }

    pub(crate) fn grid_hint(&mut self, text: &str, y: f32, height: f32) -> Result<()> {
        let mut slot = layout(0.);
        slot.centered(0., y).stretch(0.9, height);
        self.theme
            .comment
            .text
            .fitted_label(self.painter, self.window, text.as_bytes(), &slot)?;
        Ok(())
    }
}

impl Surface for Display<'_> {
    fn height(&self) -> f32 {
        self.theme.option_selected.size.height
    }

    fn backdrop(&mut self, width: f32, height: f32) -> Result<()> {
        let mut area = layout(0.);
        area.centered(0., 0.).stretch(width, height);
        self.painter.image_at(self.window, &self.theme.bg, &area)?;
        Ok(())
    }

    fn label(&mut self, text: &str, selected: bool, x: f32, y: f32) -> Result<f32> {
        if selected {
            let item = &mut self.theme.option_selected;
            item.dimensions.centered(x, y);
            item.draw_bytes(self.painter, self.window, text.as_bytes())?;
            return Ok(item.size.width);
        }
        Ok(self.theme.options.draw_option(
            self.painter,
            self.window,
            text.as_bytes(),
            layout(0.).centered(x, y),
            self.painter.screen_height(),
        )?)
    }

    fn icon(&mut self, color: StarColor, x: f32, y: f32) -> Result<()> {
        let player = self.player.ok_or("Missing menu player icon")?;
        let mut area = self.painter.area(player);
        area.right_at(x).fixed_height(0.04).center(y);
        self.painter.tinted(self.window, color, |window| {
            self.painter.image_at(window, player, &area)
        })?;
        Ok(())
    }

    fn hint(&mut self, text: &str, bottom: f32) -> Result<()> {
        self.theme
            .comment
            .dimensions
            .middle(0.)
            .screen_bottom(bottom);
        self.theme
            .comment
            .draw_bytes(self.painter, self.window, text.as_bytes())?;
        Ok(())
    }
}

trait Surface {
    fn height(&self) -> f32;
    fn backdrop(&mut self, width: f32, height: f32) -> Result<()>;
    fn label(&mut self, text: &str, selected: bool, x: f32, y: f32) -> Result<f32>;
    fn icon(&mut self, color: StarColor, x: f32, y: f32) -> Result<()>;
    fn hint(&mut self, text: &str, bottom: f32) -> Result<()>;
}

fn paint<'a>(
    surface: &mut impl Surface,
    width: f32,
    labels: impl ExactSizeIterator<Item = (&'a str, Option<StarColor>)>,
    selected: usize,
    comment: &str,
    bottom: f32,
) -> Result<f32> {
    let mut panel = super::overlay(width, surface.height(), labels.len());
    surface.backdrop(width, panel.height)?;
    for (index, (label, color)) in labels.enumerate() {
        let measured = surface.label(label, index == selected, panel.x, panel.y)?;
        if let Some(color) = color {
            surface.icon(color, panel.x, panel.y)?;
        }
        panel.measure(measured);
    }
    if !comment.is_empty() {
        surface.hint(comment, bottom)?;
    }
    Ok(panel.next_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Panel {
        width: f32,
        calls: Vec<String>,
        rows: usize,
    }

    impl Surface for Panel {
        fn height(&self) -> f32 {
            0.1
        }
        fn backdrop(&mut self, width: f32, height: f32) -> Result<()> {
            self.width = width;
            self.rows = 0;
            assert!((height - 0.255).abs() < 1e-6);
            self.calls.push("backdrop".into());
            Ok(())
        }
        fn label(&mut self, text: &str, selected: bool, x: f32, y: f32) -> Result<f32> {
            assert_eq!(x, 0.085 - self.width * 0.5);
            let expected = if self.rows == 0 { -0.0425 } else { 0.0425 };
            assert!((y - expected).abs() < 1e-6);
            self.rows += 1;
            self.calls.push(if selected {
                format!("*{text}")
            } else {
                text.into()
            });
            Ok(if selected { 0.35 } else { 0.1 })
        }
        fn icon(&mut self, color: StarColor, x: f32, y: f32) -> Result<()> {
            assert_eq!(color.r, 1.);
            assert_eq!(x, 0.085 - self.width * 0.5);
            assert!((y - 0.0425).abs() < 1e-6);
            self.calls.push("icon".into());
            Ok(())
        }
        fn hint(&mut self, text: &str, bottom: f32) -> Result<()> {
            assert_eq!(
                bottom,
                if self.calls.last().unwrap() == "icon" {
                    -0.08
                } else {
                    -0.12
                }
            );
            self.calls.push(text.into());
            Ok(())
        }
    }

    #[test]
    fn overlay_measures_selected_text_for_the_following_frame() {
        let mut panel = Panel::default();
        let labels = [("One", None), ("Deux", None)];
        let width = paint(&mut panel, 0., labels.into_iter(), 1, "Sélection", -0.12).unwrap();
        assert_eq!(panel.width, 0.);
        assert!((width - 0.52).abs() < 1e-6);
        assert_eq!(panel.calls, ["backdrop", "One", "*Deux", "Sélection"]);
        panel.calls.clear();
        paint(&mut panel, width, labels.into_iter(), 0, "", -0.12).unwrap();
        assert_eq!(panel.width, width);
        assert_eq!(panel.calls, ["backdrop", "*One", "Deux"]);
        panel.calls.clear();
        let red = StarColor {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.,
        };
        let labels = [("Resume", None), ("Voice", Some(red))];
        paint(&mut panel, width, labels.into_iter(), 1, "Player", -0.08).unwrap();
        assert_eq!(
            panel.calls,
            ["backdrop", "Resume", "*Voice", "icon", "Player"]
        );
    }
}
