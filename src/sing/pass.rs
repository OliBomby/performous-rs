//! Each pass borrows the graphics context just for the draw. Release it before
//! an instrument, menu or screen callback can use the same window.
use super::{
    StageResult,
    ffi::{Hud, StageCanvas, StageResources, VocalFrame},
};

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
    pub fn render(&self, stage: &mut super::Stage, canvas: StageCanvas<'_>) -> StageResult {
        let StageCanvas {
            painter,
            window,
            chart,
            backgrounds,
            audio,
            store,
        } = canvas;
        match *self {
            Self::Backdrop(time) => stage.draw_backdrop(painter, window, backgrounds, time),
            Self::Help(alpha) => stage.draw_help(painter, window, alpha),
            Self::Singers(frame) => {
                stage.draw_voices(painter, window, &chart.vocals, store.singers(), frame)
            }
            Self::Timer(hud) => stage.draw_clock(painter, window, chart, hud),
            Self::Results => stage.draw_results(painter, window, store.scores()),
            Self::InstrumentMenus => stage.instruments.draw_menus(painter, window),
            Self::Menu => stage.paint_menu(painter, window, audio.inputs()),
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
    pub fn apply(&self, stage: &mut super::Stage, resources: StageResources<'_>) -> StageResult {
        let StageResources {
            painter,
            chart,
            audio,
            store,
            queue,
            banners,
            ..
        } = resources;
        match *self {
            Self::Camera => stage.media.open_camera(painter),
            Self::Movie => stage.media.open_movie(painter, chart),
            Self::Graphics => stage.reload_screen(painter, chart),
            Self::Prepare(time) => stage.media.prepare(painter, time),
            Self::ChooseVoices | Self::StartVoices => {
                let choose = matches!(self, Self::ChooseVoices);
                stage.open_vocals(painter, audio, queue, &mut chart.vocals, store, choose)?;
                if choose {
                    banners.show_logo(false);
                }
                Ok(())
            }
            Self::Leave => stage.leave_song(painter, store.singers(), chart, audio, banners),
            Self::Grade => stage.grade_song(painter, &mut chart.vocals, store, banners),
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
