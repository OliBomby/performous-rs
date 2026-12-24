//! Progress updates can draw the stage or dispatch input. Release chart
//! borrows before each update and admit input only at the final one.
use super::{Stage, StageResult, StageUpdate, types::Chart};
use crate::game::ScreenId;
use crate::library::types::LoadPass;
use crate::logging::{
    record,
    types::{Level, System},
};

#[derive(Clone, Copy)]
pub(crate) enum Start {
    Enter,
    Restart,
    Reload(f64),
}

impl Start {
    // The full chart can contain instruments absent from the cached header.
    // Give players time to join unless we're resuming an existing song.
    fn position(self, controllers: bool) -> f64 {
        match self {
            Self::Reload(time) if time.is_finite() => time,
            _ if controllers => -5.,
            _ => -1.,
        }
    }
}

impl Stage {
    pub fn ready(&self) -> bool {
        self.ready
    }

    pub(crate) fn controller_events(&self, chart: &Chart, results: bool) -> bool {
        self.ready && chart.has_controllers() && !self.menu_open() && !results
    }
}

pub(super) fn open_camera(stage: &mut Stage, host: &mut impl super::Host) -> bool {
    host.camera_enabled()
        && crate::textures::camera_available(
            host.update(stage, &StageUpdate::Camera).map(|()| true),
        )
}

pub(super) fn enter(stage: &mut Stage, host: &mut impl super::Host, start: Start) -> StageResult {
    if !matches!(start, Start::Enter) {
        super::leave_stage(stage, host)?;
        host.load(LoadPass::Reload)?;
        let broken = host.chart()?.is_broken();
        host.mark_broken(broken);
    }
    stage.start();
    host.progress(stage, "Initializing webcam...", 0.1)?;
    if host.option("graphic/webcam")? {
        open_camera(stage, host);
    }

    host.progress(stage, "Loading video...", 0.2)?;
    let video = !host.chart()?.video.bytes.is_empty();
    if video
        && host.option("graphic/video")?
        && let Err(error) = host.update(stage, &StageUpdate::Movie)
    {
        record(
            System::Singing,
            Level::Warning,
            format!("Skipping video: {error}").as_bytes(),
        );
    }
    host.update(stage, &StageUpdate::Graphics)?;

    host.progress(stage, "Loading song...", 0.4)?;
    let notes = host.load(LoadPass::Notes);
    if let Err(error) = &notes {
        record(
            System::Singing,
            Level::Warning,
            format!("Aborting Song: {error}").as_bytes(),
        );
        host.activate(ScreenId::Songs);
    }
    let warning = {
        let song = host.chart()?;
        if song.warnings.is_empty() {
            None
        } else {
            let title = host.label("Song contains broken tracks!")?;
            Some(format!("{title}\n\n{}", song.warnings))
        }
    };
    if let Some(warning) = warning {
        host.warning(&warning)?;
    }
    if notes.is_err() {
        return Ok(());
    }

    let controllers = host.chart()?.has_controllers();
    if controllers {
        for stem in &host.chart()?.music.stems {
            stage.translate_stem(&stem.name, host.label(&stem.name)?);
        }
        stage.translate_stem("Instrumental", host.label("Instrumental")?);
    }
    host.output().pause(true);
    let suppress = host.option("audio/suppress_center_channel")?;
    let mute_vocals = host.option("audio/mute_vocals_track")?;
    let music = crate::playback::read_music(
        &host.chart()?.music,
        crate::playback::MIX_RATE,
        crate::playback::PlaybackMode::Stage { mute_vocals },
        suppress,
        0.,
        start.position(controllers),
    )?;
    stage.gap = music.song_gap();
    stage.gap.set_ms(host.song_gap_ms()?);
    host.output().play_music(music);

    host.progress(stage, "Loading menu...", 0.7)?;
    host.update(stage, &StageUpdate::ChooseVoices)?;
    stage.ready = true;
    host.progress(stage, "Loading complete", 1.)
}

#[test]
fn reload_keeps_the_playhead_and_restart_restores_the_countdown() {
    for (controllers, countdown) in [(false, -1.), (true, -5.)] {
        assert_eq!(Start::Enter.position(controllers), countdown);
        assert_eq!(Start::Restart.position(controllers), countdown);
        assert_eq!(Start::Reload(f64::NAN).position(controllers), countdown);
        assert_eq!(Start::Reload(37.25).position(controllers), 37.25);
    }
}
