//! Side effects of song selection. Finish the browser operation before
//! editing the queue. A queue edit may change its size between calls.
use super::{
    Browser, Screen,
    types::{Action, Command, Output, PanelHost, SongAccess},
};
use crate::game::ScreenId;
use crate::graph::AssetResult;
use crate::library::Song;
use crate::library::types::{LoadStatus, Music};
use crate::logging::{
    record,
    types::{Level, System},
};
use crate::playlist::{PlayMode, Queue};

pub(super) trait Controls {
    fn queue(&self) -> &Queue;
    fn output(&self) -> &Output;
    fn has_stage(&self) -> bool;
    fn select(&mut self, song: Song, mode: PlayMode);
    fn activate(&mut self, screen: ScreenId);
    fn notice(&mut self, message: &str) -> AssetResult<()>;
    fn save(&mut self) -> AssetResult<()>;
}

impl Controls for PanelHost<'_> {
    fn queue(&self) -> &Queue {
        self.queue
    }
    fn output(&self) -> &Output {
        self.performance.audio.output()
    }
    fn has_stage(&self) -> bool {
        self.desktop.has_stage()
    }
    fn select(&mut self, song: Song, mode: PlayMode) {
        self.performance.playing.select_song(song, mode);
    }
    fn activate(&mut self, screen: ScreenId) {
        self.desktop.activate(screen);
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
fn start_queue(host: &mut impl Controls) {
    if !host.has_stage() {
        return;
    }
    if let Some(next) = host.queue().take(0) {
        host.select(next, PlayMode::Playlist);
        host.activate(ScreenId::Sing);
    }
}

impl Screen {
    pub(super) fn apply(
        &self,
        host: &mut impl Controls,
        command: Command,
        selected: Option<Song>,
    ) -> AssetResult<()> {
        match command.action {
            Action::Pause => {
                let output = host.output();
                output.pause(!output.paused());
            }
            Action::Seek => host.output().skip_by(f64::from(command.amount)),
            Action::Sort => host.save()?,
            Action::ViewQueue => {
                record(System::Logger, Level::Debug, b"Entering screen=Playlist...");
                host.activate(ScreenId::Playlist);
            }
            Action::Intro => host.activate(ScreenId::Intro),
            Action::Shuffle | Action::ClearQueue | Action::Back => {
                let label = &self.playlist_titles()[command.amount as usize];
                record(
                    System::Logger,
                    Level::Debug,
                    format!("Selected menu option={label}").as_bytes(),
                );
                match command.action {
                    Action::Shuffle => host.queue().shuffle(),
                    Action::ClearQueue => host.queue().clear(),
                    _ => (),
                }
            }
            Action::Play | Action::Queue | Action::PlayQueue => {
                let Some(selected) = selected else {
                    return Ok(());
                };
                if selected.read().status == LoadStatus::ParserError {
                    return host
                        .notice("Song load status is error. Please check what's wrong with it.");
                }
                if command.action == Action::Play && host.has_stage() {
                    if let Some(song) = host.queue().play_or_enqueue(selected) {
                        host.select(song, PlayMode::Direct);
                        host.activate(ScreenId::Sing);
                    }
                } else {
                    host.queue().push(selected);
                    if command.action == Action::PlayQueue {
                        start_queue(host);
                    }
                }
            }
            _ => (),
        }
        Ok(())
    }
}

impl Browser {
    pub(super) fn generate_off_vocal(&self, output: &Output) -> Option<String> {
        // The preview may still be playing the previous selection.
        let song = self.selection()?;
        Some(output.generate_off_vocal(&song.read()))
    }

    /// Returns true only when the new preview needs its artwork loaded.
    pub(crate) fn update_player(
        &mut self,
        picker: &mut Screen,
        access: &SongAccess<'_>,
        output: &Output,
        art: &mut super::BrowserArt,
    ) -> AssetResult<bool> {
        use super::preview::PreviewChange;
        if picker.has_pending_beats()
            && let Some(song) = &mut art.preview
        {
            picker.collect_beats(&mut song.edit());
        }
        let change = self.preview(picker, access, output)?;
        if matches!(change, PreviewChange::Keep) {
            return Ok(false);
        }
        let suppress = access.charts.settings().read(
            "audio/suppress_center_channel",
            crate::settings::types::Item::flag,
        )?;
        let PreviewChange::Play(mut song) = change else {
            art.clear_preview();
            output.play_files(&Music::default(), true, suppress, 1., 0.)?;
            return Ok(false);
        };
        if song.read().has_controllers() {
            song.edit()
                .load_song(access.charts, crate::library::types::LoadPass::Notes, true)?;
        }
        art.clear_preview();
        let mut chart = art.preview.insert(song).edit();
        if let Err(error) = picker.play_preview(&mut chart, output, suppress) {
            use crate::logging::{
                record,
                types::{Level, System},
            };
            drop(chart);
            record(
                System::Audio,
                Level::Warning,
                format!("Skipping song preview: {error}").as_bytes(),
            );
            output.fade_to_silence(0., suppress)?;
        }
        Ok(true)
    }
}

#[test]
fn off_vocal_uses_the_highlighted_song_even_before_preview_starts() -> AssetResult<()> {
    use super::types::Live;
    let mut browser = super::new_browser(0);
    let output = crate::playback::output();
    assert_eq!(browser.generate_off_vocal(&output), None);

    let dir = tempfile::tempdir()?;
    let main = dir.path().join("main.aac");
    std::fs::copy("tests/replays/channel-change.aac", &main)?;
    std::fs::copy(&main, dir.path().join("off-vocal.aac"))?;
    let source = dir.path().join("Track.txt");
    let original = "#TITLE:Track\n#ARTIST:Artist\n#MP3:main.aac\n#BPM:120\n: 0 1 4 hi\nE";
    std::fs::write(&source, original)?;
    for index in 0..2 {
        let mut chart = crate::library::empty_chart(index);
        if index == 1 {
            chart.filename = source.clone();
            chart
                .music
                .set_track("background", main.as_os_str().as_encoded_bytes());
        }
        std::sync::Arc::make_mut(&mut browser.rows).push(Live {
            id: 0,
            song: Song::new(chart),
        });
    }
    browser.visible = vec![1, 0];
    assert_eq!(
        browser.generate_off_vocal(&output).as_deref(),
        Some("Preparing off-vocal audio…")
    );
    browser.navigate(1, true);
    assert_eq!(
        browser.generate_off_vocal(&output).as_deref(),
        Some("Generating off-vocal audio for another song")
    );
    let start = std::time::Instant::now();
    loop {
        if let Some(message) = output.off_vocal_notice() {
            assert_eq!(message, ("Off-vocal audio ready", true));
            break;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(std::fs::read_to_string(source)?, original);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Track.off-vocal.txt"))?,
        "#TITLE:Track (Off-vocal)\n#ARTIST:Artist\n#MP3:off-vocal.aac\n#BPM:120\n: 0 1 4 hi\nE"
    );
    assert_eq!(output.cycle_audio(), None);
    Ok(())
}

#[test]
fn browser_distinguishes_direct_play_from_queue_starts_and_rejects_broken_songs() -> AssetResult<()>
{
    use super::types::{Context, Labels};
    use crate::input::types::{NavButton as B, NavMenu as M};

    struct Harness {
        queued: Queue,
        selected: crate::playlist::NowPlaying,
        output: Box<Output>,
        screen: Option<ScreenId>,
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
        fn has_stage(&self) -> bool {
            self.ready
        }
        fn select(&mut self, song: Song, mode: PlayMode) {
            self.starts += 1;
            self.selected.select_song(song, mode);
        }
        fn activate(&mut self, screen: ScreenId) {
            self.screen = Some(screen);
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
        queued: crate::playlist::Queue::default(),
        selected: crate::playlist::NowPlaying::default(),
        output: crate::playback::output(),
        screen: None,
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
        picker.apply(host, command, Some(selected.clone()))
    };
    press(&mut h, &song, B::Pause, M::None)?;
    assert!(h.output.paused());
    press(&mut h, &song, B::Pause, M::None)?;
    assert!(!h.output.paused());
    press(&mut h, &song, B::Start, M::None)?;
    assert_eq!(h.screen.take(), Some(ScreenId::Sing));
    assert_eq!(h.selected.stage_song()?, &song);
    assert!(h.queued.empty());
    assert_eq!(h.selected.after_song(&h.queued), ScreenId::Songs);
    assert_eq!(h.starts, 1);
    h.queued.finish();

    press(&mut h, &song, B::None, M::BNext)?;
    press(&mut h, &song, B::Start, M::None)?;
    assert_eq!(h.queued.size(), 1);
    assert_eq!(
        h.queued.snapshot().items()[0].song.identity(),
        song.identity()
    );
    assert_eq!(h.starts, 1);

    press(&mut h, &broken, B::Start, M::None)?;
    assert_eq!((h.errors, h.starts), (1, 1));
    assert_eq!(h.queued.size(), 1);
    press(&mut h, &broken, B::None, M::BNext)?;
    press(&mut h, &broken, B::Start, M::None)?;
    press(&mut h, &broken, B::Start, M::None)?;
    assert_eq!((h.errors, h.starts), (2, 1));
    assert_eq!(h.queued.size(), 1);

    let next = Song::new(crate::library::empty_chart(2));
    press(&mut h, &next, B::None, M::BNext)?;
    press(&mut h, &next, B::Start, M::None)?;
    press(&mut h, &next, B::Start, M::None)?;
    assert_eq!(h.screen, Some(ScreenId::Sing));
    assert_eq!(h.selected.stage_song()?, &song);
    assert_eq!(h.queued.size(), 1);
    assert_eq!(
        h.queued.snapshot().items()[0].song.identity(),
        next.identity()
    );

    h.screen = None;
    press(&mut h, &song, B::Start, M::None)?;
    assert_eq!(h.screen, None);
    assert_eq!(h.queued.size(), 2);

    press(&mut h, &broken, B::None, M::BPrev)?;
    press(&mut h, &broken, B::None, M::ANext)?;
    assert_eq!(h.saves, 1);
    h.ready = false;
    start_queue(&mut h);
    assert_eq!(h.queued.size(), 2);
    h.queued.clear();
    assert_eq!(h.selected.after_song(&h.queued), ScreenId::Playlist);
    Ok(())
}
