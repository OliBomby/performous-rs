//! Side effects of song selection. Finish the browser operation before
//! editing the queue. A queue edit may change its size between calls.
use super::{
    Browser, Screen,
    ffi::{Action, Chart, Command, Output, PanelHost, Queue, SongAccess},
};
use crate::graph::AssetResult;
use crate::library::ffi::{LoadStatus, Music};
use crate::logging::{
    ffi::{Level, System},
    record,
};
use cxx::SharedPtr;
use std::pin::Pin;

pub(super) trait Controls {
    fn queue(&self) -> &Queue;
    fn output(&self) -> &Output;
    fn has_stage(&self) -> Result<bool, String>;
    fn select(&mut self, song: SharedPtr<Chart>);
    fn activate(&mut self, name: &str) -> AssetResult<()>;
    fn notice(&mut self, message: &str) -> AssetResult<()>;
    fn save(&mut self) -> AssetResult<()>;
}

impl Controls for Pin<&mut PanelHost> {
    fn queue(&self) -> &Queue {
        self.as_ref().get_ref().queue()
    }
    fn output(&self) -> &Output {
        self.audio().output()
    }
    fn has_stage(&self) -> Result<bool, String> {
        self.views().has_stage()
    }
    fn select(&mut self, song: SharedPtr<Chart>) {
        self.as_mut().playing().select_song(song);
    }
    fn activate(&mut self, name: &str) -> AssetResult<()> {
        Ok(self.views().activate(name)?)
    }
    fn notice(&mut self, message: &str) -> AssetResult<()> {
        let setup = self.as_mut().panel_setup();
        let label = setup.painter.translate(message)?;
        setup
            .host
            .banners()
            .open_dialog(setup.painter, label.as_bytes())
    }
    fn save(&mut self) -> AssetResult<()> {
        Ok(self.as_mut().save_config(false)?)
    }
}

// The stage lookup precedes removal. Activating a screen is deferred until
// the next frame and must not happen if another edit emptied the queue.
fn start_queue(host: &mut impl Controls) -> AssetResult<()> {
    if !host.has_stage()? {
        return Ok(());
    }
    let next = host.queue().take(0);
    if !next.is_null() {
        host.select(next);
        host.activate("Sing")?;
    }
    Ok(())
}

impl Screen {
    pub(super) fn apply(
        &self,
        host: &mut impl Controls,
        command: Command,
        selected: SharedPtr<Chart>,
    ) -> AssetResult<()> {
        match command.action {
            Action::Pause => {
                let output = host.output();
                output.pause(!output.paused());
            }
            Action::Seek => host.output().seek_all(f64::from(command.amount), true),
            Action::Sort => host.save()?,
            Action::ViewQueue => {
                record(System::LOGGER, Level::Debug, b"Entering screen=Playlist...");
                host.activate("Playlist")?;
            }
            Action::Intro => host.activate("Intro")?,
            Action::PlayQueue | Action::Shuffle | Action::ClearQueue | Action::Back => {
                let label = &self.playlist_titles()[command.amount as usize];
                record(
                    System::LOGGER,
                    Level::Debug,
                    format!("Selected menu option={label}").as_bytes(),
                );
                match command.action {
                    Action::PlayQueue => {
                        // This popup appends the selection directly. Only
                        // normal Play and Queue check for a parse error.
                        host.queue().push(selected);
                        start_queue(host)?;
                    }
                    Action::Shuffle => host.queue().shuffle()?,
                    Action::ClearQueue => host.queue().clear(),
                    _ => (),
                }
            }
            Action::Play | Action::Queue => {
                let Some(song) = selected.as_ref() else {
                    return Ok(());
                };
                if song.status == LoadStatus::ParserError {
                    host.notice("Song load status is error. Please check what's wrong with it.")?;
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
}

impl Browser {
    /// Returns true only when the new preview needs its artwork loaded.
    pub fn update_player(
        &mut self,
        picker: &mut Screen,
        mut access: Pin<&mut SongAccess>,
        output: &Output,
        locale: &crate::library::ffi::ChartText,
        art: &mut super::BrowserArt,
    ) -> AssetResult<bool> {
        if picker.collecting_beats() && !art.preview.is_null() {
            picker.collect_beats(access.as_mut().preview_chart(&mut art.preview)?);
        }
        let mut change = self.preview(picker, access.as_mut(), output)?;
        if !change.replace {
            return Ok(false);
        }
        if change.notes {
            access.as_mut().preview_chart(&mut change.song)?.load_song(
                locale,
                crate::library::ffi::LoadPass::Notes,
                true,
            )?;
        }
        let silent = change.song.is_null();
        art.replace_preview(change.song);
        let suppress = access.settings().read(
            "audio/suppress_center_channel",
            crate::settings::ffi::Item::flag,
        )?;
        if silent {
            output.play_files(&Music::default(), true, suppress, 1., 0.)?;
            return Ok(false);
        }

        // Loading notes may discover different paths. Read them only after
        // the pinned chart has been updated and playback has started.
        let chart = access.as_mut().preview_chart(&mut art.preview)?;
        picker.play_preview(chart, output, suppress)?;
        Ok(true)
    }
}

#[test]
fn checks_normal_play_but_appends_directly_from_the_playlist_menu() -> AssetResult<()> {
    use super::ffi::{Context, Labels, NavButton as B, NavMenu as M};

    struct Harness {
        queued: Box<Queue>,
        selected: Box<crate::playlist::NowPlaying>,
        output: Box<Output>,
        screen: String,
        starts: usize,
        errors: usize,
        saves: usize,
        ready: bool,
    }

    impl Controls for Harness {
        fn queue(&self) -> &Queue {
            &self.queued
        }
        fn output(&self) -> &Output {
            &self.output
        }
        fn has_stage(&self) -> Result<bool, String> {
            Ok(self.ready)
        }
        fn select(&mut self, song: SharedPtr<Chart>) {
            self.starts += 1;
            self.selected.select_song(song);
        }
        fn activate(&mut self, name: &str) -> AssetResult<()> {
            self.screen = name.to_owned();
            Ok(())
        }
        fn notice(&mut self, message: &str) -> AssetResult<()> {
            assert_eq!(
                message,
                "Song load status is error. Please check what's wrong with it."
            );
            self.errors += 1;
            Ok(())
        }
        fn save(&mut self) -> AssetResult<()> {
            self.saves += 1;
            Ok(())
        }
    }

    let mut h = Harness {
        queued: crate::playlist::new_queue(),
        selected: crate::playlist::now_playing(),
        output: crate::playback::output(),
        screen: String::new(),
        starts: 0,
        errors: 0,
        saves: 0,
        ready: true,
    };
    let mut picker = super::screen();
    let mut labels = Labels::default();
    labels.playlist[0] = "Play queue".into();
    picker.enter(labels);
    let song = SharedPtr::new(crate::library::empty_chart(0));
    let mut chart = crate::library::empty_chart(1);
    chart.status = LoadStatus::ParserError;
    let broken = SharedPtr::new(chart);
    let mut press = |host: &mut Harness, selected: &SharedPtr<Chart>, button: B, axis: M| {
        let command = picker.handle(
            button,
            axis,
            Context {
                playlist_empty: host.queued.empty(),
                ..Context::default()
            },
        );
        picker.apply(host, command, selected.clone())
    };
    press(&mut h, &song, B::PAUSE, M::NONE)?;
    assert!(h.output.paused());
    press(&mut h, &song, B::PAUSE, M::NONE)?;
    assert!(!h.output.paused());
    press(&mut h, &song, B::NONE, M::B_NEXT)?;
    press(&mut h, &song, B::START, M::NONE)?;
    assert_eq!(h.queued.size(), 1);
    assert_eq!(h.queued.snapshot().items[0].song.as_ptr(), song.as_ptr());
    assert_eq!(h.starts, 0);

    press(&mut h, &broken, B::START, M::NONE)?;
    assert_eq!((h.errors, h.starts), (1, 1));
    assert_eq!(h.selected.stage_song().as_ptr(), song.as_ptr());
    assert!(h.selected.score_song().is_null());
    h.selected.begin_entry();
    assert_eq!(h.screen, "Sing");
    assert!(h.queued.empty());

    h.screen.clear();
    let earlier = SharedPtr::new(crate::library::empty_chart(2));
    h.queued.push(earlier.clone());
    press(&mut h, &broken, B::NONE, M::B_NEXT)?;
    press(&mut h, &broken, B::START, M::NONE)?;
    press(&mut h, &broken, B::START, M::NONE)?;
    assert_eq!((h.errors, h.starts), (1, 2));
    assert_eq!(h.screen, "Sing");
    assert_eq!(h.selected.stage_song().as_ptr(), earlier.as_ptr());
    assert_eq!(h.selected.score_song().as_ptr(), song.as_ptr());
    assert_eq!(h.queued.size(), 1);
    assert_eq!(h.queued.snapshot().items[0].song.as_ptr(), broken.as_ptr());

    press(&mut h, &broken, B::NONE, M::B_PREV)?;
    press(&mut h, &broken, B::NONE, M::A_NEXT)?;
    assert_eq!(h.saves, 1);
    h.ready = false;
    start_queue(&mut h)?;
    assert_eq!(h.queued.size(), 1);
    Ok(())
}
