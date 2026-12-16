//! Device icons live for the lifetime of the screen. The background and
//! text are rebuilt on every visit, before enumerating available devices.
use super::{
    Assignment,
    ffi::{Discovery, Labels},
};
use crate::graph::{
    self,
    ffi::{AudioDevicesTheme, Painter, Texture, Window},
};
use cxx::SharedPtr;
use std::pin::Pin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct DeviceScreen {
    output: SharedPtr<Texture>,
    mic: SharedPtr<Texture>,
    selector: SharedPtr<Texture>,
    theme: Option<AudioDevicesTheme>,
    assignment: Box<Assignment>,
}

pub fn device_screen(painter: &Painter) -> Result<Box<DeviceScreen>> {
    Ok(Box::new(DeviceScreen {
        selector: painter.image("device_selector.svg")?,
        mic: painter.image("sing_pbox.svg")?,
        output: painter.image("icon_pdev.svg")?,
        theme: None,
        assignment: super::assignment(Vec::new(), Vec::new()),
    }))
}

impl DeviceScreen {
    pub fn open(
        &mut self,
        painter: &Painter,
        mut panel: Pin<&mut crate::menu::ffi::PanelHost>,
        discovery: &Discovery,
        labels: &Labels,
    ) -> Result<()> {
        use crate::logging::{
            ffi::{Level, System},
            record,
        };
        use crate::playback::{mic_names, microphone_columns};
        // The original screen remembers the label from its first visit.
        static SELECTED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let name = match SELECTED.get() {
            Some(name) => name,
            None => {
                let bytes = painter
                    .settings()
                    .setting("audio/backend")
                    .get()
                    .label(labels)?;
                let name = String::from_utf8(bytes)?;
                SELECTED.get_or_init(|| name)
            }
        };
        let backend = super::backend(name)?;
        record(
            System::AUDIO,
            Level::Debug,
            format!("Entering Audio Devices... detected backend={backend}").as_bytes(),
        );
        self.theme = Some(graph::audio_devices_theme(painter)?);
        let devices = super::detect(discovery, backend)?;
        // Native hash iteration order determines the microphone columns.
        let colors = microphone_columns(mic_names())?;
        self.assignment = super::assignment(devices, colors);
        self.assignment.enter(&mut panel)?;
        self.size_icons(painter)
    }

    pub fn active(&mut self) -> &mut Assignment {
        &mut self.assignment
    }

    pub fn clear(&mut self) {
        self.theme = None;
    }

    fn size_icons(&self, painter: &Painter) -> Result<()> {
        let grid = &self.assignment.grid;
        if !grid.rows.is_empty() {
            let mut mic = painter.area(&self.mic);
            let mut output = painter.area(&self.output);
            grid.size_icons(&mut mic, &mut output);
            painter.set_area(&self.mic, &mic)?;
            painter.set_area(&self.output, &output)?;
        }
        Ok(())
    }

    pub fn paint(&mut self, painter: &Painter, mut window: Pin<&mut Window>) -> Result<()> {
        let theme = self.theme.as_mut().ok_or("Missing device theme")?;
        let height = painter.screen_height();
        painter.image_at(window.as_mut(), &theme.bg, &painter.area(&theme.bg))?;
        let grid = &self.assignment.grid;
        let mut mic = painter.area(&self.mic);
        let mut output = painter.area(&self.output);
        let mut background = painter.area(&theme.device_bg);
        let mut selector = painter.area(&self.selector);
        if !grid.size_rows(&mic, &mut background, &mut selector) {
            return Ok(());
        }
        for row in &grid.rows {
            background.center(row.y);
            painter.place_image(window.as_mut(), &theme.device_bg, &background)?;
            painter.alpha(window.as_mut(), row.alpha, |window| {
                theme.device.dimensions.centered(grid.text_x, row.y);
                theme
                    .device
                    .draw_bytes(painter, window, row.label.as_bytes())
            })?;
        }
        for channel in &grid.channels {
            let (icon, area) = if channel.output {
                (&self.output, &mut output)
            } else {
                (&self.mic, &mut mic)
            };
            let tint = crate::playback::mic_color(&channel.name);
            channel.place(area, &mut selector, height);
            painter.tinted(window.as_mut(), tint, |window| {
                painter.place_image(window, icon, area)
            })?;
        }
        painter.place_image(window.as_mut(), &self.selector, &selector)?;
        let mut bar = painter.area(&theme.comment_bg);
        bar.stretch(1., 0.025);
        for (y, text_y, key) in [
            (
                -0.054,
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
            painter.image_at(window.as_mut(), &theme.comment_bg, &bar)?;
            theme
                .comment
                .dimensions
                .left_at(-0.48)
                .screen_bottom(text_y);
            theme.comment.draw_bytes(
                painter,
                window.as_mut(),
                painter.translate(key)?.as_bytes(),
            )?;
        }
        Ok(())
    }
}
