//! Each pass borrows the graphics context just for the draw. Release it before
//! an instrument, menu or screen callback can use the same window.
use super::{
    StageResult,
    ffi::{Hud, PanelHost, VocalFrame},
};
use crate::menu::ffi::PanelFrame;
use std::{ops::DerefMut, pin::Pin};

pub enum StagePass<'a> {
    Backdrop(f64),
    Help(f32),
    Singers(VocalFrame),
    Timer(&'a Hud),
    Results,
    InstrumentMenus,
    Menu,
    Title,
}

impl StagePass<'_> {
    pub fn render(&self, stage: &mut super::Stage, frame: PanelFrame<'_>) -> StageResult {
        let PanelFrame {
            mut host,
            painter,
            mut window,
            backgrounds,
            ..
        } = frame;
        let host = Pin::new(&mut host);
        let window = window.deref_mut();
        match *self {
            Self::Backdrop(time) => stage.draw_backdrop(painter, window, backgrounds, time),
            Self::Help(alpha) => stage.draw_help(painter, window, alpha),
            Self::Singers(frame) => {
                let state = host.stage_state();
                stage.draw_voices(
                    painter,
                    window,
                    &state.performance.playing.stage_chart()?.vocals,
                    state.store.singers(),
                    frame,
                )
            }
            Self::Timer(hud) => stage.draw_clock(painter, window, host.chart()?, hud),
            Self::Results => stage.draw_results(painter, window, host.song_scores().store.scores()),
            Self::InstrumentMenus => stage.instruments.draw_menus(painter, window),
            Self::Menu => stage.paint_menu(painter, window, host.audio().inputs()),
            Self::Title => stage.draw_title(painter, window),
        }
    }

    // A recording host can inspect the same draw requests without a GL context.
    #[cfg(test)]
    pub fn layer(&self) -> &'static str {
        match self {
            Self::Backdrop(_) => "backdrop",
            Self::Help(_) => "help",
            Self::Singers(_) => "singers",
            Self::Timer(_) => "timer",
            Self::Results => "results",
            Self::InstrumentMenus => "instruments",
            Self::Menu => "menu",
            Self::Title => "title",
        }
    }
}

/// Borrow the mutable song only for the update. Loading progress can
/// reenter the screen, and a reload can replace all of its vocal parts.
pub enum StageUpdate {
    Camera,
    Movie,
    Graphics,
    Prepare(f64),
    ChooseVoices,
    StartVoices,
    Grade,
    ResetLyrics,
    Leave,
}

impl StageUpdate {
    pub fn apply(&self, stage: &mut super::Stage, host: Pin<&mut PanelHost>) -> StageResult {
        match *self {
            Self::Camera => stage.media.open_camera(host.painter()),
            Self::Movie => stage.media.open_movie(host.painter(), host.chart()?),
            Self::Graphics => stage.reload_screen(host.painter(), host.chart()?),
            Self::Prepare(time) => stage.media.prepare(host.painter(), time),
            Self::ChooseVoices | Self::StartVoices => {
                let state = host.stage_state();
                let choose = matches!(self, Self::ChooseVoices);
                stage.open_vocals(
                    state.painter,
                    &state.performance.audio,
                    state.queue,
                    &state.performance.playing.stage_chart()?.vocals,
                    state.store,
                    choose,
                )?;
                if choose {
                    state.banners.show_logo(false);
                }
                Ok(())
            }
            Self::Leave => {
                let edit = host.song_edit()?;
                stage.leave_song(
                    edit.painter,
                    edit.store.singers(),
                    edit.chart,
                    edit.audio,
                    edit.banners,
                )
            }
            Self::Grade => {
                let state = host.stage_state();
                stage.grade_song(state.painter, state.store, state.banners)
            }
            Self::ResetLyrics => {
                stage.reset_lyrics();
                Ok(())
            }
        }
    }

    #[cfg(test)]
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Movie => "video",
            Self::Graphics => "graphics",
            Self::Prepare(_) => "prepare",
            Self::ChooseVoices => "voices",
            Self::StartVoices => "vocals",
            Self::Grade => "grade",
            Self::ResetLyrics => "lyrics",
            Self::Leave => "leave",
        }
    }
}
