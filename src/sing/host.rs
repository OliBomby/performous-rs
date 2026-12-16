//! A stage pass borrows only the resources it needs. Each borrow ends
//! before the next pass, even when a song queues a screen transition.
use super::{Stage, StagePass, StageResult, StageUpdate, ffi::*};
use crate::library::ffi::LoadPass;
use std::pin::Pin;

pub(crate) trait Host {
    fn settings(&self) -> &Registry;
    fn chart(&self) -> &Chart;
    fn output(&self) -> &Output;
    fn update(self: Pin<&mut Self>, stage: &mut Stage, request: &StageUpdate) -> StageResult;
    fn paint(self: Pin<&mut Self>, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult;
    fn scoring(self: Pin<&mut Self>) -> VocalScoring<'_>;
    fn timer_inputs(&self) -> TimerInputs<'_>;
    fn progress(self: Pin<&mut Self>, stage: &Stage, message: &str, fraction: f32) -> StageResult;
    fn camera_enabled(&self) -> bool;
    fn load(self: Pin<&mut Self>, pass: LoadPass) -> Result<(), String>;
    fn activate(self: Pin<&mut Self>, name: &str) -> StageResult;
    fn warning(self: Pin<&mut Self>, message: &str) -> StageResult;
    fn label(&self, name: &str) -> StageResult<String>;
    fn mix_inputs(self: Pin<&mut Self>) -> MixInputs<'_>;
    fn router(self: Pin<&mut Self>) -> &mut Router;
    fn join_hint(self: Pin<&mut Self>, message: &str) -> StageResult;
    fn painter(&self) -> StageResult<&Painter>;
    fn band_canvas(self: Pin<&mut Self>) -> StageResult<BandCanvas<'_>>;
    fn empty_results(self: Pin<&mut Self>, stage: &Stage) -> bool;
    fn mark_broken(self: Pin<&mut Self>, broken: bool);
    fn post_scores(self: Pin<&mut Self>) -> Result<bool, String>;
    fn playing(self: Pin<&mut Self>) -> &mut NowPlaying;
    fn flash(self: Pin<&mut Self>, key: &str) -> StageResult;

    fn option(&self, name: &str) -> Result<bool, String> {
        self.settings().read(name, crate::settings::ffi::Item::flag)
    }

    fn karaoke(&self) -> Result<bool, String> {
        Ok(self
            .settings()
            .read("game/karaoke_mode", crate::settings::ffi::Item::count)?
            != 0)
    }

    fn results_timeout(&self) -> Result<u32, String> {
        self.settings()
            .read("game/results_timeout", crate::settings::ffi::Item::count)
            .map(u32::from)
    }
}

impl Host for PanelHost {
    fn settings(&self) -> &Registry {
        self.painter().settings()
    }
    fn chart(&self) -> &Chart {
        self.chart()
    }
    fn output(&self) -> &Output {
        self.audio().output()
    }

    fn update(self: Pin<&mut Self>, stage: &mut Stage, request: &StageUpdate) -> StageResult {
        request.apply(stage, self.resources())
    }
    fn paint(self: Pin<&mut Self>, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult {
        pass.render(stage, self.canvas())
    }
    fn scoring(self: Pin<&mut Self>) -> VocalScoring<'_> {
        let frame = self.resources();
        VocalScoring {
            singers: frame.store.singers(),
            vocals: &mut frame.chart.vocals,
        }
    }
    fn timer_inputs(&self) -> TimerInputs<'_> {
        TimerInputs {
            chart: self.chart(),
            output: self.output(),
            settings: self.settings(),
            microphones: self.audio().inputs().count(),
        }
    }
    fn progress(self: Pin<&mut Self>, _: &Stage, message: &str, fraction: f32) -> StageResult {
        Ok(self.progress(message, fraction)?)
    }
    fn camera_enabled(&self) -> bool {
        self.views().camera_enabled
    }
    fn load(self: Pin<&mut Self>, pass: LoadPass) -> Result<(), String> {
        let load = self.resources();
        load.chart
            .load_song(load.locale, pass, pass == LoadPass::Reload)
    }
    fn activate(self: Pin<&mut Self>, name: &str) -> StageResult {
        Ok(self.views().activate(name)?)
    }
    fn warning(self: Pin<&mut Self>, message: &str) -> StageResult {
        let frame = self.resources();
        frame.banners.open_dialog(frame.painter, message.as_bytes())
    }
    fn label(&self, name: &str) -> StageResult<String> {
        Ok(self.painter().translate(name)?)
    }
    fn mix_inputs(self: Pin<&mut Self>) -> MixInputs<'_> {
        let frame = self.resources();
        MixInputs {
            chart: frame.chart,
            output: frame.audio.output(),
        }
    }
    fn router(self: Pin<&mut Self>) -> &mut Router {
        self.router()
    }
    fn join_hint(self: Pin<&mut Self>, message: &str) -> StageResult {
        self.resources().banners.join_hint(message);
        Ok(())
    }
    fn painter(&self) -> StageResult<&Painter> {
        Ok(self.painter())
    }
    fn band_canvas(self: Pin<&mut Self>) -> StageResult<BandCanvas<'_>> {
        self.band_canvas().map_err(Into::into)
    }
    fn empty_results(self: Pin<&mut Self>, stage: &Stage) -> bool {
        stage.empty_results(self.song_scores().store.scores())
    }
    fn mark_broken(self: Pin<&mut Self>, broken: bool) {
        self.song_scores().mark_broken(broken);
    }
    fn post_scores(self: Pin<&mut Self>) -> Result<bool, String> {
        self.song_scores().post_scores()
    }
    fn playing(self: Pin<&mut Self>) -> &mut NowPlaying {
        self.playing()
    }
    fn flash(self: Pin<&mut Self>, key: &str) -> StageResult {
        let frame = self.resources();
        Ok(frame
            .banners
            .flash_option(frame.painter.settings(), key, frame.labels)?)
    }
}
