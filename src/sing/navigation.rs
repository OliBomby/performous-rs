//! Navigation is sampled before device registration. A join can consume
//! the start button and change whether grading or skipping is available.
use super::Stage;
use super::ffi::{Action, Command, Join, Playback, Prompts, Tracks};
use crate::input::ffi::{DevType, SourceType};
use std::pin::Pin;

pub(crate) fn stage_action(
    stage: &mut Stage,
    mut host: Pin<&mut impl super::Host>,
    state: Playback,
    event: &Action,
    timeout: u32,
) -> super::StageResult {
    let tracks = Tracks::from(host.chart()?);
    let control = stage.control(tracks, state, event, timeout);
    if control.try_join {
        try_join(stage, host.as_mut(), event)?;
    }
    let instruments = !stage.instruments.empty();
    let singers = !stage.singers.empty();
    let command = stage.after_join(&control, state, instruments, singers);
    match command {
        Command::Fade => host.output().fade_out(crate::playback::MIX_RATE.into(), 1.),
        Command::Advance => advance(host)?,
        Command::Songs => host.activate("Songs")?,
        Command::Playlist => host.activate("Playlist")?,
        Command::Open => host.output().pause(!host.output().paused()),
        Command::Select | Command::Decrease => {
            select_menu(stage, host.as_mut(), command == Command::Decrease)?;
            if !stage.menu_open() && host.output().paused() {
                host.output().pause(false);
            }
        }
        Command::Grade => host.update(stage, &super::StageUpdate::Grade)?,
        Command::Skip => {
            let delta = stage.singers.skip(&host.chart()?.vocals, state.time);
            if delta.is_finite() {
                host.output().seek_all(delta, true);
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn select_menu(
    stage: &mut Stage,
    mut host: Pin<&mut impl super::Host>,
    decrease: bool,
) -> super::StageResult {
    let next = stage.activate_menu(decrease);
    if next.begin {
        host.as_mut()
            .update(stage, &super::StageUpdate::StartVoices)?;
    }
    if next.broken {
        host.as_mut().mark_broken(true);
    }
    if !next.screen.is_empty() {
        host.activate(&next.screen)?;
    }
    Ok(())
}

pub(crate) fn advance(mut host: Pin<&mut impl super::Host>) -> super::StageResult {
    // The original queues a playlist fallback first. In regular mode
    // Players supersedes that pending request even without a high score.
    if !host.as_mut().post_scores()? {
        host.as_mut().activate("Playlist")?;
    }
    if host.karaoke()? {
        host.activate("Playlist")?;
    } else {
        host.as_mut().playing().begin_entry();
        host.activate("Players")?;
    }
    Ok(())
}

fn try_join(
    stage: &mut Stage,
    mut host: Pin<&mut impl super::Host>,
    event: &Action,
) -> super::StageResult {
    let Ok(mut claim) = host.as_mut().router().claim(event.source) else {
        return Ok(());
    };
    match super::join_attempt(&mut claim) {
        Join::Hint => {
            let keys = event.source.kind == SourceType::KEYBOARD;
            let message = stage.prompts.join_hint(claim.device, keys).to_owned();
            host.join_hint(&message)?
        }
        Join::Accept => stage.add_player(host.painter()?, host.output(), host.chart()?, claim)?,
        _ => {}
    }
    Ok(())
}

impl Prompts {
    fn join_hint(&self, device: DevType, keys: bool) -> &str {
        let hints = match device {
            DevType::DANCEPAD => &self.dance_join,
            DevType::GUITAR => &self.guitar_join,
            _ => &self.drum_join,
        };
        &hints[usize::from(!keys)]
    }
}

#[test]
fn join_hints_distinguish_keyboard_and_instrument_buttons() {
    use crate::input::ffi::DevType;
    let labels = super::ffi::Prompts {
        dance_join: ["UP".into(), "step".into()],
        guitar_join: ["1".into(), "green".into()],
        drum_join: ["space".into(), "kick".into()],
        ..Default::default()
    };
    for (device, keyboard, instrument) in [
        (DevType::DANCEPAD, "UP", "step"),
        (DevType::GUITAR, "1", "green"),
        (DevType::DRUMS, "space", "kick"),
    ] {
        assert_eq!(labels.join_hint(device, true), keyboard);
        assert_eq!(labels.join_hint(device, false), instrument);
    }
}
