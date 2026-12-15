//! Side effects of song selection. Finish the browser operation before
//! editing the queue. A queue edit may change its size between calls.
use super::{
    Browser, Screen,
    ffi::{Action, Controls, NavButton, NavMenu, Output, SongAccess},
};
use crate::library::ffi::{LoadStatus, Music};
use crate::logging::{
    ffi::{Level, System},
    record,
};
use std::pin::Pin;

// The stage lookup precedes removal. Activating a screen is deferred until
// the next frame and must not happen if another edit emptied the queue.
fn start_queue(mut host: Pin<&mut Controls>) -> Result<(), cxx::Exception> {
    if !host.has_stage()? {
        return Ok(());
    }
    let next = host.queue().take(0);
    if !next.is_null() {
        host.as_mut().playing().select_song(next);
        host.activate("Sing")?;
    }
    Ok(())
}

impl Browser {
    pub fn dispatch(
        &mut self,
        picker: &mut Screen,
        mut access: Pin<&mut SongAccess>,
        mut host: Pin<&mut Controls>,
        output: &Output,
        button: NavButton,
        axis: NavMenu,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let empty = host.queue().empty();
        let command = self.control(picker, access.as_mut(), button, axis, empty)?;
        match command.action {
            Action::Pause => output.pause(!output.paused()),
            Action::Seek => output.seek_all(f64::from(command.amount), true),
            Action::Sort => host.save_config(false)?,
            Action::ViewQueue => {
                record(System::LOGGER, Level::Debug, b"Entering screen=Playlist...");
                host.activate("Playlist")?;
            }
            Action::Intro => host.activate("Intro")?,
            Action::PlayQueue | Action::Shuffle | Action::ClearQueue | Action::Back => {
                let label = &picker.playlist_titles()[command.amount as usize];
                record(
                    System::LOGGER,
                    Level::Debug,
                    format!("Selected menu option={label}").as_bytes(),
                );
                match command.action {
                    Action::PlayQueue => {
                        // This popup appends the selection directly. Only
                        // normal Play and Queue check for a parse error.
                        host.queue().push(self.selected());
                        start_queue(host)?;
                    }
                    Action::Shuffle => host.queue().shuffle()?,
                    Action::ClearQueue => host.queue().clear(),
                    _ => (),
                }
            }
            Action::Play | Action::Queue => {
                let selected = self.selected();
                let Some(song) = selected.as_ref() else {
                    return Ok(());
                };
                if song.status == LoadStatus::ParserError {
                    host.as_mut()
                        .notice("Song load status is error. Please check what's wrong with it.")?;
                } else {
                    host.queue().push(selected);
                }
                // The original checks the size even after showing an error:
                // a single previously queued song can still be started.
                if host.queue().size() == 1 && command.action == Action::Play {
                    start_queue(host)?;
                }
            }
            _ => (),
        }
        Ok(())
    }

    pub fn update_player(
        &mut self,
        picker: &mut Screen,
        access: Pin<&mut SongAccess>,
        mut host: Pin<&mut Controls>,
        output: &Output,
        locale: &crate::library::ffi::ChartText,
        art: &mut super::BrowserArt,
    ) -> Result<(), Box<dyn std::error::Error>> {
        host.as_mut().logo(!picker.jukebox())?;
        if picker.collecting_beats() && !art.preview.is_null() {
            picker.collect_beats(host.as_mut().preview_chart(&mut art.preview)?);
        }
        let mut change = self.preview(picker, access, output)?;
        if !change.replace {
            return Ok(());
        }
        if change.notes {
            host.as_mut().preview_chart(&mut change.song)?.load_song(
                locale,
                crate::library::ffi::LoadPass::Notes,
                true,
            )?;
        }
        let silent = change.song.is_null();
        art.replace_preview(change.song);
        let suppress = host.settings().read(
            "audio/suppress_center_channel",
            crate::settings::ffi::Item::flag,
        )?;
        if silent {
            output.play_files(&Music::default(), true, suppress, 1., 0.)?;
            return Ok(());
        }

        // Loading notes may discover different paths. Read them only after
        // the pinned chart has been updated and playback has started.
        let chart = host.as_mut().preview_chart(&mut art.preview)?;
        picker.play_preview(chart, output, suppress)?;
        art.show_preview(host.painter()?)
    }
}
