//! Loading is synchronous, but the desktop can draw or deliver events during
//! a progress update. Only the final progress update admits play input.
use super::{
    Stage, StageUpdate,
    ffi::{Chart, LoadText},
    setup_delay,
};

use crate::logging::{
    ffi::{Level, System},
    record,
};
use std::pin::Pin;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Loading {
    Camera,
    Video,
    Notes,
    Music,
    Menu,
    Complete,
    Done,
}
pub struct Load {
    pub step: Loading,
    pub progress: f32,
    pub delay: f64,
    pub translate_stems: bool,
}

impl Stage {
    pub fn abort_load(&mut self) {
        self.loading = None;
    }

    pub fn ready(&self) -> bool {
        self.loading == Some(Loading::Done)
    }

    pub fn next_load(&mut self, chart: &Chart) -> Load {
        self.advance(chart.has_controllers())
    }

    fn advance(&mut self, controllers: bool) -> Load {
        use Loading as L;
        let step = self.loading.unwrap_or(L::Done);
        let mut load = Load {
            step,
            progress: 0.0,
            delay: 0.0,
            translate_stems: false,
        };
        let (next, progress) = match step {
            L::Camera => (L::Video, 0.1),
            L::Video => (L::Notes, 0.2),
            L::Notes => (L::Music, 0.4),
            L::Music => {
                // A cached header may no longer describe the tracks on disk.
                // Choose the countdown only after the full chart is loaded.
                load.translate_stems = controllers;
                load.delay = setup_delay(load.translate_stems);
                (L::Menu, 0.0)
            }
            L::Menu => (L::Complete, 0.7),
            L::Complete => (L::Done, 1.0),
            L::Done => return load,
        };
        self.loading = Some(next);
        load.progress = progress;
        load
    }

    pub fn controller_events(&self, chart: &Chart, results: bool) -> bool {
        self.ready() && chart.has_controllers() && !self.menu_open() && !results
    }
}

pub(super) fn open_camera(stage: &mut Stage, host: Pin<&mut impl super::Host>) -> bool {
    host.camera_enabled()
        && crate::textures::camera_available(
            host.update(stage, &StageUpdate::Camera).map(|()| true),
        )
}

/// Progress callbacks may draw and dispatch input. Never hold the live
/// stage or chart across one, or across the replacement of the note data.
pub(crate) fn enter(
    stage: &mut Stage,
    mut host: Pin<&mut impl super::Host>,
    text: &LoadText,
) -> Result<(), Box<dyn std::error::Error>> {
    stage.start();
    loop {
        let instruments = host.chart()?.has_controllers();
        let load = stage.advance(instruments);
        match load.step {
            Loading::Camera => {
                host.as_mut().progress(stage, &text.camera, load.progress)?;
                if host.option("graphic/webcam")? {
                    open_camera(stage, host.as_mut());
                }
            }
            Loading::Video => {
                host.as_mut().progress(stage, &text.video, load.progress)?;
                if !host.chart()?.video.bytes.is_empty() && host.option("graphic/video")? {
                    host.as_mut().update(stage, &StageUpdate::Movie)?;
                }
                host.as_mut().update(stage, &StageUpdate::Graphics)?;
            }
            Loading::Notes => {
                host.as_mut().progress(stage, &text.notes, load.progress)?;
                if let Err(error) = host.as_mut().load(crate::library::ffi::LoadPass::Notes) {
                    stage.abort_load();
                    record(
                        System::SINGING,
                        Level::Warning,
                        format!("Aborting Song: {error}").as_bytes(),
                    );
                    host.as_mut().activate("Songs")?;
                }
                let warnings = &host.chart()?.warnings;
                if !warnings.is_empty() {
                    let message = format!("{}\n\n{warnings}", text.broken);
                    host.as_mut().warning(&message)?;
                }
            }
            Loading::Music => {
                if load.translate_stems {
                    for index in 0..host.chart()?.music.stems.len() {
                        let name = host.chart()?.music.stems[index].name.clone();
                        let label = host.label(&name)?;
                        stage.translate_stem(&name, label);
                    }
                    let label = text.instrumental.clone();
                    stage.translate_stem("Instrumental", label);
                }
                host.output().pause(true);
                let suppress = host.option("audio/suppress_center_channel")?;
                host.output()
                    .play_files(&host.chart()?.music, false, suppress, 0.0, load.delay)?;
            }
            Loading::Menu => {
                host.as_mut().progress(stage, &text.menu, load.progress)?;
                host.as_mut().update(stage, &StageUpdate::ChooseVoices)?;
            }
            Loading::Complete => {
                host.as_mut()
                    .progress(stage, &text.complete, load.progress)?;
                return Ok(());
            }
            Loading::Done => return Ok(()),
        }
    }
}
