//! Singing screen resources are owned by the stage until the song ends.
//! Setup and cleanup borrow the live audio session, chart and scorebook.
use super::{Stage, enter, ffi::*};
use crate::{charts::ffi::VocalParts, playback::Singers, scores, settings::ffi::Item};
use std::pin::Pin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(crate) fn load_stage(stage: &mut Stage, host: Pin<&mut impl super::Host>) -> Result<()> {
    let labels = LoadText {
        camera: host.label("Initializing webcam...")?,
        video: host.label("Loading video...")?,
        notes: host.label("Loading song...")?,
        menu: host.label("Loading menu...")?,
        complete: host.label("Loading complete")?,
        broken: host.label("Song contains broken tracks!")?,
        instrumental: host.label("Instrumental")?,
    };
    enter(stage, host, &labels)
}

pub(crate) fn leave_stage(stage: &mut Stage, mut host: Pin<&mut impl super::Host>) -> Result<()> {
    host.as_mut().router().enable_devices(false);
    host.update(stage, &super::StageUpdate::Leave)?;
    Ok(())
}

impl Stage {
    pub fn reload_screen(&mut self, painter: &Painter, chart: &Chart) -> Result<()> {
        self.reload(
            painter,
            Prompts {
                skip: painter.translate("   ENTER to skip instrumental break")?,
                autoplay: painter.translate("   Autoplay enabled")?,
                grading: painter.translate("   Remember to wait for grading!")?,
                prepare: painter.translate("   Prepare for the next song!")?,
                choose: painter.translate("   Choose your next song!")?,
                dance_join: [
                    painter.translate("Press UP to join dance!")?,
                    painter.translate("Step UP to join!")?,
                ],
                guitar_join: [
                    painter.translate("Press 1 to join guitar!")?,
                    painter.translate("Press GREEN to join!")?,
                ],
                drum_join: [
                    painter.translate("Press SPACE to join drums!")?,
                    painter.translate("KICK to join!")?,
                ],
            },
        )?;
        self.media.load_picture(painter, &chart.background.bytes)
    }

    pub fn open_vocals(
        &mut self,
        painter: &Painter,
        audio: &Session,
        queue: &Queue,
        parts: &VocalParts,
        store: &mut scores::Store,
        choose: bool,
    ) -> Result<()> {
        let (singers, board) = store.results();
        if choose {
            let count = audio.inputs().count().min(crate::playback::MAX_ANALYZERS);
            let labels = VoiceLabels {
                start: painter.caption("Start", "Start performing")?,
                quit: painter.caption("Quit", "Exit to song browser")?,
                duet: painter.translate("Duet mode")?,
                normal: painter.translate("Normal mode")?,
                mode_help: painter.translate("Switch between duet and regular singing mode")?,
                track_help: painter.translate("Change vocal track")?,
            };
            if !self.choose_parts(count, parts, labels) {
                return Ok(());
            }
        }
        let mode = painter
            .settings()
            .read("game/notegraphscalingmode", Item::count)?;
        self.setup_vocals(painter, parts, singers, board, audio, mode.into())?;
        let skip = !queue.empty() || painter.settings().read("game/autoplay", Item::flag)?;
        self.pause_options(
            skip,
            PauseLabels {
                resume: painter.caption("Resume", "Back to performing!")?,
                restart: painter.caption("Restart", "Start the song\nfrom the beginning")?,
                skip: painter.caption("Skip", "Skip current song")?,
                abort: painter.caption("Abort", "Exit to song browser and mark song broken")?,
                quit: painter.caption("Quit", "Exit to song browser")?,
            },
        );
        audio.output().pause(false);
        Ok(())
    }

    pub fn grade_song(
        &mut self,
        painter: &Painter,
        store: &mut scores::Store,
        banners: &mut Banners,
    ) -> Result<()> {
        let (singers, board) = store.results();
        board.finish_vocals(singers);
        let mut panel = scores::score_panel(painter)?;
        banners.show_logo(true);
        panel.grade(painter, board, singers, &mut self.instruments)?;
        self.results = Some(panel);
        Ok(())
    }

    pub fn has_results(&self) -> bool {
        self.results.is_some()
    }

    pub fn empty_results(&self, board: &Board) -> bool {
        !self.has_results() || board.rows().is_empty()
    }

    pub fn draw_results(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        board: &Board,
    ) -> Result<()> {
        if let Some(panel) = &mut self.results {
            panel.draw(painter, window, board)?;
        }
        Ok(())
    }

    pub fn leave_song(
        &mut self,
        painter: &Painter,
        singers: &mut Singers,
        chart: &mut Chart,
        audio: &Session,
        banners: &mut Banners,
    ) -> Result<()> {
        singers.clear();
        self.clear_views();
        self.media.clear();
        chart.drop_notes();
        self.reset();
        let suppress = painter
            .settings()
            .read("audio/suppress_center_channel", Item::flag)?;
        audio.output().fade_to_silence(0., suppress)?;
        if audio.output().paused() {
            audio.toggle_pause();
        }
        banners.show_logo(true);
        Ok(())
    }
}
