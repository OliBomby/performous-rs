//! A stage pass borrows only the resources it needs. Each borrow ends
//! before the next pass, even when a song queues a screen transition.
use super::{Stage, StageResult, types::*};
use crate::game::ScreenId;
use crate::library::types::LoadPass;

/// Shared playback handles hold no chart or graphics guards. Sample them
/// again after each effect, which may have changed the song or paused audio.
pub(crate) struct Session<'a> {
    pub playing: &'a crate::playlist::NowPlaying,
    pub output: &'a Output,
    pub queue: &'a Queue,
}

impl<'a> Session<'a> {
    pub fn chart(&self) -> Result<crate::library::ChartRead<'a>, &'static str> {
        self.playing.stage_chart()
    }

    pub fn after_song(&self) -> ScreenId {
        self.playing.after_song(self.queue)
    }
}

pub(crate) enum StagePass<'a> {
    Backdrop(f64),
    Help(f32),
    Singers(VocalFrame),
    Timer(&'a Hud),
    Results,
    InstrumentMenus,
    Menu,
    Title,
}

pub(crate) trait Host {
    fn session(&self) -> Session<'_>;
    fn settings(&self) -> &Registry;
    fn pause_labels(&self) -> StageResult<PauseLabels> {
        let painter = self.painter()?;
        Ok(PauseLabels {
            resume: painter.caption("Resume", "Back to performing!"),
            restart: painter.caption("Restart", "Start the song\nfrom the beginning"),
            skip: painter.caption("Skip", "Skip current song"),
            abort: painter.caption("Abort", "Exit to song browser and mark song broken"),
            quit: painter.caption("Quit", "Exit to song browser"),
        })
    }
    fn camera(&mut self, stage: &mut Stage) -> StageResult {
        stage.media.open_camera(self.painter()?)
    }
    fn movie(&mut self, stage: &mut Stage) -> StageResult {
        stage.media.open_movie(self.painter()?, &*self.session().chart()?)
    }
    fn graphics(&mut self, stage: &mut Stage) -> StageResult {
        stage.reload_screen(self.painter()?, &*self.session().chart()?)
    }
    fn prepare_media(&mut self, stage: &mut Stage, time: f64) -> StageResult {
        stage.media.prepare(self.painter()?, time)
    }
    fn vocals(&mut self, stage: &mut Stage, choose: bool) -> StageResult;
    fn grade(&mut self, stage: &mut Stage) -> StageResult;
    fn leave(&mut self, stage: &mut Stage) -> StageResult;
    fn paint(&mut self, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult;
    fn update_scoring(&mut self);
    fn has_microphones(&self) -> bool;
    fn progress(&mut self, stage: &Stage, key: &str, fraction: f32) -> StageResult;
    fn camera_enabled(&self) -> bool;
    fn load(&mut self, pass: LoadPass) -> Result<(), String>;
    fn activate(&mut self, screen: ScreenId);
    fn warning(&mut self, message: &str) -> StageResult;
    fn label(&self, name: &str) -> StageResult<String> {
        Ok(self.painter()?.translate(name))
    }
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
        self.settings().read(name, crate::settings::types::Item::flag)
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
    fn session(&self) -> Session<'_> {
        Session {
            playing: &self.performance.playing,
            output: self.performance.audio.output(),
            queue: self.queue,
        }
    }
    fn settings(&self) -> &Registry {
        crate::settings::desktop_settings()
    }
    fn vocals(&mut self, stage: &mut Stage, choose: bool) -> StageResult {
        stage.open_vocals(
            self.system.painter,
            &self.performance.audio,
            &self.performance.playing.stage_chart()?.vocals,
            &mut self.performance.results,
            choose,
        )?;
        if choose {
            self.banners.show_logo(false);
        }
        Ok(())
    }
    fn grade(&mut self, stage: &mut Stage) -> StageResult {
        stage.grade_song(self.system.painter, &mut self.performance.results, self.banners)
    }
    fn leave(&mut self, stage: &mut Stage) -> StageResult {
        stage.leave_song(
            self.system.painter,
            &mut self.performance.results.singers,
            &mut *self.performance.playing.edit_stage()?,
            &self.performance.audio,
            self.banners,
        )
    }

    fn paint(&mut self, stage: &mut Stage, pass: &StagePass<'_>) -> StageResult {
        let painter = self.system.painter;
        let window = &mut *self.window()?;
        match *pass {
            StagePass::Backdrop(time) => stage.draw_backdrop(painter, window, &mut self.library.backgrounds, time),
            StagePass::Help(alpha) => stage.draw_help(painter, window, alpha),
            StagePass::Singers(frame) => stage.draw_voices(
                painter,
                window,
                &self.performance.playing.stage_chart()?.vocals,
                &mut self.performance.results.singers,
                frame,
            ),
            StagePass::Timer(hud) => stage.draw_clock(painter, window, &*self.chart()?, hud),
            StagePass::Results => stage.draw_results(painter, window, &self.performance.results.board),
            StagePass::InstrumentMenus => stage.instruments.draw_menus(painter, window),
            StagePass::Menu => stage.paint_menu(painter, window, self.performance.audio.inputs()),
            StagePass::Title => stage.draw_title(painter, window),
        }
    }

    fn update_scoring(&mut self) {
        self.performance.results.singers.update_scoring(false);
    }
    fn has_microphones(&self) -> bool {
        self.performance.audio.inputs().count() > 0
    }
    fn progress(&mut self, _: &Stage, key: &str, fraction: f32) -> StageResult {
        self.progress(&self.system.painter.translate(key), fraction)
    }
    fn camera_enabled(&self) -> bool {
        self.desktop.camera_enabled
    }
    fn load(&mut self, pass: LoadPass) -> Result<(), String> {
        let result = self.performance.playing.edit_stage()?.load_song(pass, false);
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
        self.banners.open_dialog(self.system.painter, message.as_bytes())
    }
    fn mix(&mut self, stage: &mut Stage, mute: bool) -> StageResult {
        let mix = stage.plan_mix(&*self.chart()?, mute);
        self.performance.audio.output().apply_mix(mix);
        Ok(())
    }
    fn router(&mut self) -> &mut Router {
        self.performance.controllers.router()
    }
    fn join_hint(&mut self, message: &str) {
        self.banners.join_hint(message);
    }
    fn painter(&self) -> StageResult<&Painter> {
        Ok(self.system.painter)
    }
    fn band_canvas(&mut self) -> StageResult<BandCanvas<'_>> {
        Ok(BandCanvas {
            window: self.window()?,
            frame: BandFrame {
                painter: self.system.painter,
                output: self.performance.audio.output(),
                chart: self.performance.playing.stage_chart()?,
                desktop: self.desktop,
                banners: self.banners,
                version: self.version,
            },
        })
    }
    fn empty_results(&mut self, stage: &Stage) -> bool {
        stage.empty_results(&self.performance.results.board)
    }
    fn mark_broken(&mut self, broken: bool) {
        self.song_scores().mark_broken(broken);
    }
    fn song_gap_ms(&self) -> StageResult<i32> {
        let song = self.performance.playing.stage_song()?;
        Ok(self.library.history.get().index().gap_ms(song))
    }
    fn save_song_gap(&mut self, gap_ms: i32) -> StageResult {
        let song = self.performance.playing.stage_song()?;
        self.library.history.get().index().set_gap_ms(song, gap_ms);
        Ok(())
    }
    fn begin_entry(&mut self) {
        self.performance.playing.begin_entry();
    }
    fn notice(&mut self, message: &str) {
        self.banners.notice_text(message);
    }
    fn flash(&mut self, key: &str) -> StageResult {
        Ok(self.banners.flash_option(self.system.painter.settings(), key)?)
    }
}
