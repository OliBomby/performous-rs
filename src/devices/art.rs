//! Load the device icons with the rest of the theme on each visit.
use super::{Assignment, HELP_BOTTOM, HELP_HEIGHT};
use crate::graph::Image;
use crate::graph::{
    self,
    types::{AudioDevicesTheme, DrawState, Painter},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct DeviceScreen {
    output: Image,
    mic: Image,
    selector: Image,
    theme: Option<AudioDevicesTheme>,
    assignment: Assignment,
}

pub(crate) fn device_screen() -> Box<DeviceScreen> {
    Box::new(DeviceScreen {
        selector: Image::default(),
        mic: Image::default(),
        output: Image::default(),
        theme: None,
        assignment: super::assignment(Vec::new(), Vec::new()),
    })
}

impl DeviceScreen {
    pub(crate) fn open(
        &mut self,
        painter: &Painter,
        panel: &mut crate::menu::types::PanelHost<'_>,
    ) -> Result<()> {
        use crate::logging::{
            record,
            types::{Level, System},
        };
        use crate::playback::mic_names;
        let setting = painter.settings().setting("audio/backend");
        let backend = super::backend(setting.get().enum_name())?;
        record(
            System::Audio,
            Level::Debug,
            format!("Entering Audio Devices... detected backend={backend}").as_bytes(),
        );
        self.selector = painter.image("device_selector.svg")?;
        self.mic = painter.image("sing_pbox.svg")?;
        self.output = painter.image("icon_pdev.svg")?;
        self.theme = Some(graph::audio_devices_theme(painter)?);
        let devices = super::detect(panel.discovery, backend)?;
        self.assignment = super::assignment(devices, mic_names());
        self.assignment.enter(panel)?;
        Ok(())
    }

    pub fn active(&mut self) -> &mut Assignment {
        &mut self.assignment
    }

    pub fn clear(&mut self) {
        self.theme = None;
        self.selector = Image::default();
        self.mic = Image::default();
        self.output = Image::default();
    }

    pub(crate) fn paint(&mut self, painter: &Painter, window: &mut DrawState) -> Result<()> {
        let theme = self.theme.as_mut().ok_or("Missing device theme")?;
        let height = painter.screen_height();
        painter.image_at(window, &theme.bg, &painter.area(&theme.bg))?;
        let grid = &self.assignment.grid;
        let mut mic = painter.area(&self.mic);
        let mut output = painter.area(&self.output);
        // The icon textures may still be queued on the first frame.
        if mic.aspect == 0. || output.aspect == 0. {
            return Ok(());
        }
        grid.size_icons(&mut mic, &mut output);
        let mut background = painter.area(&theme.device_bg);
        let mut selector = painter.area(&self.selector);
        if !grid.size_rows(&mic, &mut background, &mut selector) {
            return Ok(());
        }
        let (scale, selector_scale) =
            self.assignment
                .fit_rows(height, mic.height.max(output.height), selector.height);
        mic.fixed_width(mic.width * scale);
        output.fixed_width(output.width * scale);
        selector.fixed_width(selector.width * selector_scale);
        background.stretch(background.width, background.height * scale);
        let grid = &self.assignment.grid;
        let rows = &grid.rows[grid.visible.clone()];
        for row in rows {
            background.center(row.y);
            painter.place_image(window, &theme.device_bg, &background)?;
            painter.alpha(window, row.alpha, |window| {
                theme.device.dimensions.centered(grid.text_x, row.y);
                theme
                    .device
                    .draw_bytes(painter, window, row.label.as_bytes())
            })?;
        }
        if rows.len() < grid.rows.len() {
            let top = rows[0].y - background.height * 0.5;
            let bottom = rows[rows.len() - 1].y + background.height * 0.5;
            let unit = (bottom - top) / grid.rows.len() as f32;
            let thumb = top + grid.visible.start as f32 * unit;
            for (start, end, alpha) in [
                (top, bottom, 0.2),
                (thumb, thumb + rows.len() as f32 * unit, 0.7),
            ] {
                let bar = crate::textures::solid(0.488, start, 0.493, end);
                painter.alpha(window, alpha, |window| {
                    painter.solid_strip(window, &bar.vertices)
                })?;
            }
        }
        for channel in grid.channels.iter().filter(|channel| channel.visible) {
            let (icon, area) = if channel.output {
                (&self.output, &mut output)
            } else {
                (&self.mic, &mut mic)
            };
            let tint = crate::playback::mic_color(&channel.name);
            channel.place(area, &mut selector, height);
            painter.tinted(window, tint, |window| {
                painter.place_image(window, icon, area)
            })?;
        }
        painter.place_image(window, &self.selector, &selector)?;
        let mut bar = painter.area(&theme.comment_bg);
        bar.stretch(1., HELP_HEIGHT);
        for (y, text_y, key) in [
            (
                -HELP_BOTTOM,
                -0.067,
                "Use arrow keys to configure. Hit Enter/Start to save and test or Esc/Select to cancel. Ctrl + R to reset defaults",
            ),
            (
                -0.01,
                -0.023,
                "For advanced device configuration, use command line parameter --audio (use --audiohelp for details).",
            ),
        ] {
            bar.middle(0.).screen_bottom(y);
            painter.image_at(window, &theme.comment_bg, &bar)?;
            theme
                .comment
                .dimensions
                .left_at(-0.48)
                .screen_bottom(text_y);
            theme
                .comment
                .draw_bytes(painter, window, painter.translate(key)?.as_bytes())?;
        }
        Ok(())
    }
}
