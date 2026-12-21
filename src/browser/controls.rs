//! Side effects of song selection. Finish the browser operation before
//! editing the queue. A queue edit may change its size between calls.
use super::{
    Browser, Screen,
    types::{Action, Command, Output, PanelHost, SongAccess},
};
use crate::graph::AssetResult;
use crate::library::Song;
use crate::library::types::{LoadStatus, Music};
use crate::logging::{
    record,
    types::{Level, System},
};
use crate::playlist::Queue;

pub(super) trait Controls {
    fn queue(&self) -> &Queue;
    fn output(&self) -> &Output;
    fn has_stage(&self) -> Result<bool, String>;
    fn select(&mut self, song: Song);
    fn activate(&mut self, name: &str) -> AssetResult<()>;
    fn notice(&mut self, message: &str) -> AssetResult<()>;
    fn save(&mut self) -> AssetResult<()>;
}

impl Controls for PanelHost<'_> {
    fn queue(&self) -> &Queue {
        PanelHost::queue(self)
    }
    fn output(&self) -> &Output {
        self.audio().output()
    }
    fn has_stage(&self) -> Result<bool, String> {
        self.views().has_stage()
    }
    fn select(&mut self, song: Song) {
        self.playing().select_song(song);
    }
    fn activate(&mut self, name: &str) -> AssetResult<()> {
        Ok(self.views().activate(name)?)
    }
    fn notice(&mut self, message: &str) -> AssetResult<()> {
        let label = self.painter.translate(message)?;
        self.banners.open_dialog(self.painter, label.as_bytes())
    }
    fn save(&mut self) -> AssetResult<()> {
        self.save_config(false)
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
        selected: Song,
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
                let Some(status) = selected.read().map(|song| song.status) else {
                    return Ok(());
                };
                if status == LoadStatus::ParserError {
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
        access: &SongAccess<'_>,
        output: &Output,
        art: &mut super::BrowserArt,
    ) -> AssetResult<bool> {
        if picker.has_pending_beats()
            && let Some(mut chart) = art.preview.edit()
        {
            picker.collect_beats(&mut chart);
        }
        let mut change = self.preview(picker, access, output)?;
        if !change.replace {
            return Ok(false);
        }
        if change.notes {
            change
                .song
                .edit()
                .ok_or("No active song preview")?
                .load_song(access.charts, crate::library::types::LoadPass::Notes, true)?;
        }
        let silent = change.song.is_null();
        art.replace_preview(change.song);
        let suppress = access.text().settings().read(
            "audio/suppress_center_channel",
            crate::settings::types::Item::flag,
        )?;
        if silent {
            output.play_files(&Music::default(), true, suppress, 1., 0.)?;
            return Ok(false);
        }

        // Loading notes may discover different paths. Read them only after
        // the pinned chart has been updated and playback has started.
        let mut chart = art.preview.edit().ok_or("No active song preview")?;
        if let Err(error) = picker.play_preview(&mut chart, output, suppress) {
            use crate::logging::{
                record,
                types::{Level, System},
            };
            drop(chart);
            record(
                System::AUDIO,
                Level::Warning,
                format!("Skipping song preview: {error}").as_bytes(),
            );
            output.fade_to_silence(0., suppress)?;
        }
        Ok(true)
    }
}

#[test]
fn checks_normal_play_but_appends_directly_from_the_playlist_menu() -> AssetResult<()> {
    use super::types::{Context, Labels, NavButton as B, NavMenu as M};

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
        fn select(&mut self, song: Song) {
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
    let song = Song::new(crate::library::empty_chart(0));
    let mut chart = crate::library::empty_chart(1);
    chart.status = LoadStatus::ParserError;
    let broken = Song::new(chart);
    let mut press = |host: &mut Harness, selected: &Song, button: B, axis: M| {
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
    assert_eq!(
        h.queued.snapshot().items()[0].song.identity(),
        song.identity()
    );
    assert_eq!(h.starts, 0);

    press(&mut h, &broken, B::START, M::NONE)?;
    assert_eq!((h.errors, h.starts), (1, 1));
    assert_eq!(h.selected.stage_song().identity(), song.identity());
    assert!(h.selected.score_song().is_null());
    h.selected.begin_entry();
    assert_eq!(h.screen, "Sing");
    assert!(h.queued.empty());

    h.screen.clear();
    let earlier = Song::new(crate::library::empty_chart(2));
    h.queued.push(earlier.clone());
    press(&mut h, &broken, B::NONE, M::B_NEXT)?;
    press(&mut h, &broken, B::START, M::NONE)?;
    press(&mut h, &broken, B::START, M::NONE)?;
    assert_eq!((h.errors, h.starts), (1, 2));
    assert_eq!(h.screen, "Sing");
    assert_eq!(h.selected.stage_song().identity(), earlier.identity());
    assert_eq!(h.selected.score_song().identity(), song.identity());
    assert_eq!(h.queued.size(), 1);
    assert_eq!(
        h.queued.snapshot().items()[0].song.identity(),
        broken.identity()
    );

    press(&mut h, &broken, B::NONE, M::B_PREV)?;
    press(&mut h, &broken, B::NONE, M::A_NEXT)?;
    assert_eq!(h.saves, 1);
    h.ready = false;
    start_queue(&mut h)?;
    assert_eq!(h.queued.size(), 1);
    Ok(())
}
