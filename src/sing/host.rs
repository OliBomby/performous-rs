//! A stage pass borrows only the resources it needs. Each borrow ends
//! before the next pass, even when a song queues a screen transition.
use super::{Stage, StagePass, StageResult, StageUpdate, types::*};
use crate::library::types::LoadPass;
use crate::playback::Singers;

pub(crate) trait Host {
    fn settings(&self) -> &Registry;
    fn chart(&self) -> StageResult<crate::library::ChartRead<'_>>;
    fn output(&self) -> &Output;
    fn update(&mut self, stage: &mut Stage, request: &StageUpdate) -> StageResult;
    fn paint(&mut self, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult;
    fn scoring(&mut self) -> &mut Singers;
    fn timer_inputs(&self) -> StageResult<TimerInputs<'_>>;
    fn progress(&mut self, stage: &Stage, message: &str, fraction: f32) -> StageResult;
    fn camera_enabled(&self) -> bool;
    fn load(&mut self, pass: LoadPass) -> Result<(), String>;
    fn activate(&mut self, name: &str) -> StageResult;
    fn warning(&mut self, message: &str) -> StageResult;
    fn label(&self, name: &str) -> StageResult<String>;
    fn mix(&mut self, stage: &mut Stage, mute: bool) -> StageResult;
    fn router(&mut self) -> &mut Router;
    fn join_hint(&mut self, message: &str) -> StageResult;
    fn painter(&self) -> StageResult<&Painter>;
    fn band_canvas(&mut self) -> StageResult<BandCanvas<'_>>;
    fn empty_results(&mut self, stage: &Stage) -> bool;
    fn mark_broken(&mut self, broken: bool);
    fn post_scores(&mut self) -> Result<bool, String>;
    fn playing(&mut self) -> &mut NowPlaying;
    fn flash(&mut self, key: &str) -> StageResult;

    fn option(&self, name: &str) -> Result<bool, String> {
        self.settings()
            .read(name, crate::settings::types::Item::flag)
    }

    fn karaoke(&self) -> Result<bool, String> {
        Ok(self
            .settings()
            .read("game/karaoke_mode", crate::settings::types::Item::count)?
            != 0)
    }

    fn results_timeout(&self) -> Result<u32, String> {
        self.settings()
            .read("game/results_timeout", crate::settings::types::Item::count)
            .map(u32::from)
    }
}

impl Host for PanelHost<'_> {
    fn settings(&self) -> &Registry {
        crate::settings::desktop_settings()
    }
    fn chart(&self) -> StageResult<crate::library::ChartRead<'_>> {
        Ok(self.chart()?)
    }
    fn output(&self) -> &Output {
        self.audio().output()
    }

    fn update(&mut self, stage: &mut Stage, request: &StageUpdate) -> StageResult {
        request.apply(stage, self)
    }
    fn paint(&mut self, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult {
        pass.render(stage, self)
    }
    fn scoring(&mut self) -> &mut Singers {
        self.song_scores().store.singers()
    }
    fn timer_inputs(&self) -> StageResult<TimerInputs<'_>> {
        Ok(TimerInputs {
            chart: self.chart()?,
            output: self.output(),
            microphones: self.audio().inputs().count(),
        })
    }
    fn progress(&mut self, _: &Stage, message: &str, fraction: f32) -> StageResult {
        self.progress(message, fraction)
    }
    fn camera_enabled(&self) -> bool {
        self.views().camera_enabled
    }
    fn load(&mut self, pass: LoadPass) -> Result<(), String> {
        let result = {
            let mut load = self.song_edit().map_err(|error| error.to_string())?;
            load.chart.load_song(load.locale, pass, false)
        };
        #[cfg(feature = "webserver")]
        if pass == LoadPass::Reload {
            self.loader.progress().metadata_changed();
        }
        result
    }
    fn activate(&mut self, name: &str) -> StageResult {
        Ok(self.views().activate(name)?)
    }
    fn warning(&mut self, message: &str) -> StageResult {
        self.banners.open_dialog(self.painter, message.as_bytes())
    }
    fn label(&self, name: &str) -> StageResult<String> {
        Ok(self.painter().translate(name)?)
    }
    fn mix(&mut self, stage: &mut Stage, mute: bool) -> StageResult {
        let session = self.performance();
        let mix = stage.plan_mix(&*session.playing.stage_chart()?, mute);
        let audio = if let Some(name) = mix.insert {
            let mut frame = self.song_edit()?;
            frame.chart.music.entry(name);
            frame.audio
        } else {
            session.audio()
        };
        audio.output().apply_mix(mix.streams);
        Ok(())
    }
    fn router(&mut self) -> &mut Router {
        self.performance_mut().controllers.router()
    }
    fn join_hint(&mut self, message: &str) -> StageResult {
        self.banners().join_hint(message);
        Ok(())
    }
    fn painter(&self) -> StageResult<&Painter> {
        Ok(self.painter())
    }
    fn band_canvas(&mut self) -> StageResult<BandCanvas<'_>> {
        Ok(BandCanvas {
            window: self.window()?,
            frame: BandFrame {
                painter: self.painter,
                output: self.performance.audio.output(),
                chart: self.performance.playing.stage_chart()?,
                desktop: self.desktop,
                banners: self.banners,
                version: self.version,
            },
        })
    }
    fn empty_results(&mut self, stage: &Stage) -> bool {
        stage.empty_results(self.song_scores().store.scores())
    }
    fn mark_broken(&mut self, broken: bool) {
        self.song_scores().mark_broken(broken);
    }
    fn post_scores(&mut self) -> Result<bool, String> {
        self.song_scores().post_scores()
    }
    fn playing(&mut self) -> &mut NowPlaying {
        self.playing()
    }
    fn flash(&mut self, key: &str) -> StageResult {
        Ok(self
            .banners
            .flash_option(self.painter.settings(), key, self.labels)?)
    }
}
