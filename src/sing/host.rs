//! A stage pass borrows only the resources it needs. Each borrow ends
//! before the next pass, even when a song queues a screen transition.
use super::{Stage, StagePass, StageResult, StageUpdate, types::*};
use crate::game::ScreenId;
use crate::library::types::LoadPass;

pub(crate) trait Host {
    fn settings(&self) -> &Registry;
    fn playing(&self) -> &crate::playlist::NowPlaying;
    fn chart(&self) -> StageResult<crate::library::ChartRead<'_>> {
        Ok(self.playing().stage_chart()?)
    }
    fn after_song(&self) -> ScreenId {
        self.playing().after_song(self.queue())
    }
    fn output(&self) -> &Output;
    fn queue(&self) -> &Queue;
    fn pause_labels(&self) -> StageResult<PauseLabels> {
        let painter = self.painter()?;
        Ok(PauseLabels {
            resume: painter.caption("Resume", "Back to performing!")?,
            restart: painter.caption("Restart", "Start the song\nfrom the beginning")?,
            skip: painter.caption("Skip", "Skip current song")?,
            abort: painter.caption("Abort", "Exit to song browser and mark song broken")?,
            quit: painter.caption("Quit", "Exit to song browser")?,
        })
    }
    fn update(&mut self, stage: &mut Stage, request: &StageUpdate) -> StageResult;
    fn paint(&mut self, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult;
    fn update_scoring(&mut self);
    fn has_microphones(&self) -> bool;
    fn progress(&mut self, stage: &Stage, key: &str, fraction: f32) -> StageResult;
    fn camera_enabled(&self) -> bool;
    fn load(&mut self, pass: LoadPass) -> Result<(), String>;
    fn activate(&mut self, screen: ScreenId);
    fn warning(&mut self, message: &str) -> StageResult;
    fn label(&self, name: &str) -> StageResult<String>;
    fn mix(&mut self, stage: &mut Stage, mute: bool) -> StageResult;
    fn router(&mut self) -> &mut Router;
    fn join_hint(&mut self, message: &str);
    fn painter(&self) -> StageResult<&Painter>;
    fn band_canvas(&mut self) -> StageResult<BandCanvas<'_>>;
    fn empty_results(&mut self, stage: &Stage) -> bool;
    fn mark_broken(&mut self, broken: bool);
    fn song_gap_ms(&self) -> StageResult<i32>;
    fn save_song_gap(&mut self, gap_ms: i32) -> StageResult;
    fn begin_entry(&mut self);
    fn notice(&mut self, message: &str);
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
    fn queue(&self) -> &Queue {
        self.queue
    }
    fn settings(&self) -> &Registry {
        crate::settings::desktop_settings()
    }
    fn playing(&self) -> &crate::playlist::NowPlaying {
        &self.performance.playing
    }
    fn output(&self) -> &Output {
        self.performance.audio.output()
    }

    fn update(&mut self, stage: &mut Stage, request: &StageUpdate) -> StageResult {
        request.apply(stage, self)
    }
    fn paint(&mut self, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult {
        pass.render(stage, self)
    }
    fn update_scoring(&mut self) {
        self.library.history.singers().update_scoring(false);
    }
    fn has_microphones(&self) -> bool {
        self.performance.audio.inputs().count() > 0
    }
    fn progress(&mut self, _: &Stage, key: &str, fraction: f32) -> StageResult {
        self.progress(&self.painter.translate(key)?, fraction)
    }
    fn camera_enabled(&self) -> bool {
        self.desktop.camera_enabled
    }
    fn load(&mut self, pass: LoadPass) -> Result<(), String> {
        let result = self
            .performance
            .playing
            .edit_stage()?
            .load_song(self.locale, pass, false);
        #[cfg(feature = "webserver")]
        if pass == LoadPass::Reload {
            self.library.loader.progress().metadata_changed();
        }
        result
    }
    fn activate(&mut self, screen: ScreenId) {
        self.desktop.activate(screen);
    }
    fn warning(&mut self, message: &str) -> StageResult {
        self.banners.open_dialog(self.painter, message.as_bytes())
    }
    fn label(&self, name: &str) -> StageResult<String> {
        Ok(self.painter.translate(name)?)
    }
    fn mix(&mut self, stage: &mut Stage, mute: bool) -> StageResult {
        let mix = stage.plan_mix(&*self.chart()?, mute);
        self.output().apply_mix(mix);
        Ok(())
    }
    fn router(&mut self) -> &mut Router {
        self.performance.controllers.router()
    }
    fn join_hint(&mut self, message: &str) {
        self.banners.join_hint(message);
    }
    fn painter(&self) -> StageResult<&Painter> {
        Ok(self.painter)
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
        stage.empty_results(self.library.history.scores())
    }
    fn mark_broken(&mut self, broken: bool) {
        self.song_scores().mark_broken(broken);
    }
    fn song_gap_ms(&self) -> StageResult<i32> {
        let song = self.performance.playing.stage_song()?;
        Ok(self.library.history.index().gap_ms(song))
    }
    fn save_song_gap(&mut self, gap_ms: i32) -> StageResult {
        let song = self.performance.playing.stage_song()?;
        self.library.history.index().set_gap_ms(song, gap_ms);
        Ok(())
    }
    fn begin_entry(&mut self) {
        self.performance.playing.begin_entry();
    }
    fn notice(&mut self, message: &str) {
        self.banners.notice_text(message);
    }
    fn flash(&mut self, key: &str) -> StageResult {
        Ok(self
            .banners
            .flash_option(self.painter.settings(), key, self.labels)?)
    }
}
