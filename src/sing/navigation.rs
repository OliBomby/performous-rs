//! Navigation is sampled before device registration. A join can consume
//! the start button and change whether grading or skipping is available.
use super::Stage;
use super::types::{Action, Command, Join, Playback, Prompts, Tracks};
use crate::game::ScreenId;
use crate::input::types::{DevType, SourceType};

pub(crate) fn stage_action(
    stage: &mut Stage,
    host: &mut impl super::Host,
    state: Playback,
    event: &Action,
    timeout: u32,
) -> super::StageResult {
    let tracks = Tracks::from(&*host.session().chart()?);
    let control = stage.control(tracks, state, event, timeout);
    if control.try_join {
        try_join(stage, host, event)?;
    }
    let instruments = !stage.instruments.empty();
    let singers = !stage.singers.empty();
    let command = stage.after_join(&control, state, instruments, singers);
    match command {
        Command::Fade => host.session().output.fade_out(crate::playback::MIX_RATE.into(), 1.),
        Command::Advance => advance(host)?,
        Command::Songs => host.activate(ScreenId::Songs),
        Command::Playlist => host.activate(ScreenId::Playlist),
        Command::Open => {
            // Requests can arrive or disappear while this song is playing.
            let session = host.session();
            let skip = (state.autoplay && session.playing.allows_autoplay()) || !session.queue.empty();
            stage.pause_options(skip, host.pause_labels()?);
            host.session().output.pause(true);
        }
        Command::Select | Command::Decrease => {
            select_menu(stage, host, command == Command::Decrease)?;
            if !stage.menu_open() && host.session().output.paused() {
                host.session().output.pause(false);
            }
        }
        Command::Grade => host.grade(stage)?,
        Command::Skip => {
            let delta = stage
                .singers
                .skip_with_gap(&host.session().chart()?.vocals, state.time, stage.gap.seconds());
            if delta.is_finite() {
                host.session().output.skip_by(delta);
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn select_menu(stage: &mut Stage, host: &mut impl super::Host, decrease: bool) -> super::StageResult {
    use super::types::MenuAction::*;
    use crate::logging::{self, Level, System};
    fn enter(host: &mut impl super::Host, screen: ScreenId) {
        let line = format!("Entering screen={}...", screen.name());
        logging::record(System::Logger, Level::Debug, line.as_bytes());
        host.activate(screen);
    }
    match stage.activate(decrease) {
        Begin => host.vocals(stage, false)?,
        Abort => {
            host.mark_broken(true);
            host.activate(ScreenId::Songs);
        }
        Quit => host.activate(ScreenId::Songs),
        Restart => enter(host, ScreenId::Sing),
        Skip => {
            let next = host.session().after_song();
            enter(host, next);
        }
        Leave => enter(host, ScreenId::Songs),
        Idle | Mode | Track | Resume => {}
    }
    Ok(())
}

pub(crate) fn advance(host: &mut impl super::Host) -> super::StageResult {
    // The scanner owns the live catalog link. This performance may still be
    // using a queued chart from before the latest rescan.
    if host.karaoke()? {
        host.activate(host.session().after_song());
    } else {
        host.begin_entry();
        host.activate(ScreenId::Players);
    }
    Ok(())
}

fn try_join(stage: &mut Stage, host: &mut impl super::Host, event: &Action) -> super::StageResult {
    let Ok(mut claim) = host.router().claim(event.source) else {
        return Ok(());
    };
    match super::join_attempt(&mut claim) {
        Join::Hint => {
            let keys = event.source.kind == SourceType::Keyboard;
            host.join_hint(stage.prompts.join_hint(claim.device, keys));
        }
        Join::Accept => {
            let session = host.session();
            stage.add_player(host.painter()?, session.output, &*session.chart()?, claim)?;
        }
        _ => {}
    }
    Ok(())
}

impl Prompts {
    fn join_hint(&self, device: DevType, keys: bool) -> &str {
        let hints = match device {
            DevType::DancePad => &self.dance_join,
            DevType::Guitar => &self.guitar_join,
            _ => &self.drum_join,
        };
        &hints[usize::from(!keys)]
    }
}

#[test]
fn join_hints_distinguish_keyboard_and_instrument_buttons() {
    use crate::input::types::DevType;
    let labels = super::types::Prompts {
        dance_join: ["UP".into(), "step".into()],
        guitar_join: ["1".into(), "green".into()],
        drum_join: ["space".into(), "kick".into()],
        ..Default::default()
    };
    for (device, keyboard, instrument) in [
        (DevType::DancePad, "UP", "step"),
        (DevType::Guitar, "1", "green"),
        (DevType::Drums, "space", "kick"),
    ] {
        assert_eq!(labels.join_hint(device, true), keyboard);
        assert_eq!(labels.join_hint(device, false), instrument);
    }
}
