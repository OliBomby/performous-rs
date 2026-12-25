//! Between-song screen. Menu labels describe a single queue snapshot.
//! Titles, menu actions and covers use the same snapshot.
use super::{Choice, List, MenuFrame, Schedule, Snapshot, Update, art::ArtUpdate, covers};
use crate::game::ScreenId;
use crate::library::Song;
use crate::{
    graph::types::{DrawState, Painter},
    input::types::{NavButton, NavMenu},
    menu::types::{Caption, PanelHost},
    settings::types::Item,
};

type ScreenResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) trait Host {
    fn queue(&self) -> &super::Queue;
    fn timeout(&self) -> Result<u32, String>;
    fn flag(&self, key: &str) -> Result<bool, String>;
    fn progress(&mut self, message: &str, value: f32) -> ScreenResult;
    fn camera_enabled(&self) -> bool;
    fn update(&mut self, art: &mut super::Art, change: ArtUpdate) -> ScreenResult;
    fn pause(&mut self);
    fn translate(&self, key: &str) -> std::io::Result<String>;
    fn has_stage(&self) -> bool;
    fn fallback_song(&mut self) -> ScreenResult<Option<Song>>;
    fn select(&mut self, song: Song);
    fn activate(&mut self, screen: ScreenId);

    fn open_camera(&mut self, art: &mut super::Art) -> ScreenResult<bool> {
        if !self.flag("graphic/webcam")? || !self.camera_enabled() {
            return Ok(false);
        }
        self.update(art, ArtUpdate::Camera)?;
        Ok(true)
    }
}

impl Host for PanelHost<'_> {
    fn queue(&self) -> &super::Queue {
        self.queue
    }
    fn timeout(&self) -> Result<u32, String> {
        self.painter
            .settings()
            .read("game/playlist_screen_timeout", Item::count)
            .map(u32::from)
    }
    fn flag(&self, key: &str) -> Result<bool, String> {
        self.painter.settings().read(key, Item::flag)
    }
    fn progress(&mut self, message: &str, value: f32) -> ScreenResult {
        let message = self.painter.translate(message)?;
        self.progress(&message, value)
    }
    fn camera_enabled(&self) -> bool {
        self.desktop.camera_enabled
    }
    fn update(&mut self, art: &mut super::Art, change: ArtUpdate) -> ScreenResult {
        art.apply(change, self.painter)
    }
    fn pause(&mut self) {
        self.performance.audio.toggle_pause();
    }
    fn translate(&self, key: &str) -> std::io::Result<String> {
        self.painter.translate(key)
    }
    fn has_stage(&self) -> bool {
        self.desktop.has_stage()
    }
    fn fallback_song(&mut self) -> ScreenResult<Option<Song>> {
        let mut frame = self.browse();
        frame.list.search("")?;
        Ok(frame.list.songs.playlist_song(fastrand::usize))
    }
    fn select(&mut self, song: Song) {
        self.performance
            .playing
            .select_song(song, super::PlayMode::Playlist);
    }
    fn activate(&mut self, screen: ScreenId) {
        self.desktop.activate(screen);
    }
}

fn labels(choice: Choice) -> (&'static str, &'static str) {
    match choice {
        Choice::Continue => ("Continue", "Continue playing"),
        Choice::Add => ("Add songs", "Open the song browser to add more songs"),
        Choice::Shuffle => ("Shuffle", "Randomize the order of the playlist"),
        Choice::Clear => ("Clear and exit", "Remove all the songs from the list"),
        Choice::Start => ("Continue", "Start the song already!"),
        Choice::PlayFirst => (
            "Play first",
            "Ignore the playlist's order and play this song first",
        ),
        Choice::Remove => ("Remove", "Remove this song from the list"),
        Choice::MoveUp => ("Move up", "Move this song up the list"),
        Choice::MoveDown => ("Move down", "Move this song down the list"),
        Choice::Back => ("Back", "Back to playlist viewer"),
    }
}

fn play_next(host: &mut impl Host) -> ScreenResult<bool> {
    if !host.has_stage() {
        return Ok(false);
    }
    // A remote edit can empty the queue during the countdown.
    let next = match host.queue().take(0) {
        Some(song) => Some(song),
        None if host.flag("game/autoplay")? => host.fallback_song()?,
        None => None,
    };
    let Some(next) = next else {
        host.activate(ScreenId::Songs);
        return Ok(false);
    };
    host.select(next);
    host.activate(ScreenId::Sing);
    Ok(true)
}

impl List {
    pub(crate) fn start(&mut self, host: &mut impl Host, art: &mut super::Art) -> ScreenResult {
        host.progress("Initializing webcam...", 0.1)?;
        crate::textures::camera_available(host.open_camera(art));
        host.pause();
        if self.enter(
            host.timeout()?,
            host.flag("game/autoplay")?,
            host.queue().empty(),
        ) {
            // Activation is deferred until the next screen transition.
            host.activate(ScreenId::Songs);
        }
        host.progress("Loading song timestamps...", 0.2)?;
        self.refresh(host)?;
        host.update(art, ArtUpdate::Graphics)?;
        Ok(())
    }

    pub(crate) fn leave(&mut self, host: &mut impl Host, art: &mut super::Art) -> ScreenResult {
        self.clear();
        host.update(art, ArtUpdate::ReleaseTheme)?;
        host.pause();
        host.update(art, ArtUpdate::ReleaseSources)?;
        Ok(())
    }

    fn refresh(&mut self, host: &impl Host) -> ScreenResult {
        let songs = host.queue().snapshot();
        self.rebuild(screen_titles(host, &songs)?, songs);
        Ok(())
    }

    pub(crate) fn dispatch(
        &mut self,
        host: &mut impl Host,
        button: NavButton,
        axis: NavMenu,
    ) -> ScreenResult {
        let selection = host.queue().dispatch(self, button, axis);
        match selection.update {
            Update::Pause => host.pause(),
            Update::Show => {
                self.captions.clear();
                for i in 0..self.choices().len() {
                    let (name, comment) = labels(self.choices()[i]);
                    self.captions.push(Caption {
                        name: host.translate(name)?,
                        comment: host.translate(comment)?,
                    });
                }
            }
            Update::PlayNext => {
                play_next(host)?;
            }
            Update::Play(song) => {
                host.select(song);
                host.activate(ScreenId::Sing);
            }
            Update::Shuffle | Update::Rebuild => {
                if selection.update == Update::Shuffle {
                    host.queue().shuffle();
                }
                self.refresh(host)?;
            }
            Update::Browse => host.activate(ScreenId::Songs),
            Update::Idle => {}
        }
        Ok(())
    }

    pub(crate) fn draw(
        &mut self,
        host: &mut PanelHost<'_>,
        art: &mut super::Art,
        painter: &Painter,
        window: &mut DrawState,
    ) -> ScreenResult {
        self.present(&mut Canvas {
            host,
            art,
            painter,
            window,
        })
    }

    fn present(&mut self, scene: &mut impl Presentation) -> ScreenResult {
        scene.paint(Layer::Background)?;
        // A successful advance draws the last frame of the outgoing screen.
        if self.expired() && !scene.advance()? {
            return Ok(());
        }
        if scene.queue().take_edit() {
            let songs = scene.queue().snapshot();
            self.remote_edit(scene.titles(&songs)?, songs);
        }
        scene.paint(Layer::Camera)?;
        scene.paint(Layer::Menu(&MenuFrame {
            layout: self.layout(),
            titles: self.titles(),
            captions: if self.choices().is_empty() {
                &[]
            } else {
                &self.captions
            },
            selected: self.selected() as usize,
        }))?;
        let songs = self.displayed();
        scene.paint(Layer::Covers(songs, covers(songs.items().len())))
    }
}

fn titles(
    songs: &Snapshot,
    timeout: u32,
    translate: impl Fn(&str) -> std::io::Result<String>,
) -> ScreenResult<Vec<String>> {
    let mut schedule = Schedule::default();
    let mut titles = Vec::with_capacity(songs.items().len() + 1);
    for (i, entry) in songs.items().iter().enumerate() {
        let song = entry.song.read();
        let duration = entry.duration;
        let info = &song.info;
        let requested = entry
            .requested_by
            .as_ref()
            .map(|name| format!("[{name}] {}", info.artist));
        schedule.tentative = i >= songs.confirmed;
        let caption = schedule.caption(
            i as u32 + 1,
            requested.as_deref().unwrap_or(&info.artist),
            &info.title,
            duration,
            timeout,
        );
        titles.push(translate(&caption)?);
    }
    titles.push(translate("View more options")?);
    Ok(titles)
}

fn screen_titles(host: &impl Host, songs: &Snapshot) -> ScreenResult<Vec<String>> {
    titles(songs, host.timeout()?, |s| host.translate(s))
}

enum Layer<'a> {
    Background,
    Camera,
    Menu(&'a MenuFrame<'a>),
    Covers(&'a Snapshot, super::Covers),
}

trait Presentation {
    fn queue(&self) -> &super::Queue;
    fn advance(&mut self) -> ScreenResult<bool>;
    fn titles(&self, songs: &Snapshot) -> ScreenResult<Vec<String>>;
    fn paint(&mut self, layer: Layer<'_>) -> ScreenResult;
}

struct Canvas<'a, 'host> {
    host: &'a mut PanelHost<'host>,
    art: &'a mut super::Art,
    painter: &'a Painter,
    window: &'a mut DrawState,
}

impl Presentation for Canvas<'_, '_> {
    fn queue(&self) -> &super::Queue {
        self.host.queue()
    }
    fn advance(&mut self) -> ScreenResult<bool> {
        play_next(self.host)
    }
    fn titles(&self, songs: &Snapshot) -> ScreenResult<Vec<String>> {
        screen_titles(self.host, songs)
    }

    fn paint(&mut self, layer: Layer<'_>) -> ScreenResult {
        let window = &mut *self.window;
        let painter = self.painter;
        match layer {
            Layer::Background => {
                self.art
                    .background(painter, window, &mut self.host.library.backgrounds)
            }
            Layer::Camera => self.art.webcam(painter, window),
            Layer::Menu(menu) => self.art.menu(painter, window, menu),
            Layer::Covers(songs, positions) => self.art.covers(painter, window, songs, &positions),
        }
    }
}

#[test]
fn the_two_continue_options_have_distinct_help_text() {
    assert_eq!(labels(Choice::Continue), ("Continue", "Continue playing"));
    assert_eq!(
        labels(Choice::Start),
        ("Continue", "Start the song already!")
    );
}

#[test]
fn cover_stack_only_draws_the_front_nine_in_back_to_front_order() {
    let positions = super::covers(12);
    let indices: Vec<_> = positions.layers().map(|(index, _)| index).collect();
    assert_eq!(indices, [8, 7, 6, 5, 4, 3, 2, 1, 0]);
    assert!(super::covers(0).layers().next().is_none());
}

#[test]
fn edits_refresh_titles_and_covers_together() {
    struct Frame {
        queue: super::Queue,
        log: Vec<String>,
    }
    impl Frame {
        fn add(&self, title: &str) {
            let mut song = crate::library::empty_chart(0);
            song.info.artist = "artist".into();
            song.info.title = title.into();
            song.set_cached_duration(3.75);
            self.queue.push(crate::library::Song::new(song));
        }
    }
    impl Presentation for Frame {
        fn queue(&self) -> &super::Queue {
            &self.queue
        }
        fn advance(&mut self) -> ScreenResult<bool> {
            self.log.push("advance".into());
            Ok(false)
        }
        fn titles(&self, songs: &Snapshot) -> ScreenResult<Vec<String>> {
            titles(songs, 5, |label| Ok(label.to_owned()))
        }
        fn paint(&mut self, layer: Layer<'_>) -> ScreenResult {
            match layer {
                Layer::Background => self.log.push("background".into()),
                Layer::Camera => self.log.push("camera".into()),
                Layer::Menu(frame) => {
                    for row in frame.layout.rows.iter().take(frame.layout.count) {
                        self.log
                            .push(frame.titles[row.index].split("  ").next().unwrap().into());
                    }
                }
                Layer::Covers(songs, positions) => {
                    assert_eq!(positions.count, songs.items().len());
                    self.log.push(format!("covers {}", positions.count));
                }
            }
            Ok(())
        }
    }
    let mut scene = Frame {
        queue: super::Queue::default(),
        log: Vec::new(),
    };
    let mut viewer = super::list();
    scene.add("first");
    scene.add("second");
    viewer.enter(5, false, false);
    let songs = scene.queue.snapshot();
    viewer.rebuild(scene.titles(&songs).unwrap(), songs);
    viewer.navigate(NavButton::None, NavMenu::ANext);
    scene.add("third");
    scene.queue.notify_edit();
    viewer.present(&mut scene).unwrap();
    assert_eq!(viewer.selected(), 1);
    assert_eq!(
        scene.log,
        [
            "background",
            "camera",
            "#1: artist - first 00:00",
            "#2: artist - second 00:08",
            "#3: artist - third 00:17",
            "View more options",
            "covers 3"
        ]
    );
    scene.log.clear();
    viewer.present(&mut scene).unwrap();
    assert_eq!(
        scene.log,
        [
            "background",
            "camera",
            "#1: artist - first 00:00",
            "#2: artist - second 00:08",
            "#3: artist - third 00:17",
            "View more options",
            "covers 3"
        ]
    );
    scene.log.clear();
    scene.queue.move_song(1, 2);
    scene.queue.notify_edit();
    viewer.present(&mut scene).unwrap();
    assert_eq!(viewer.selected(), 2);
    viewer.navigate(NavButton::None, NavMenu::ANext);
    scene.add("fourth");
    scene.queue.notify_edit();
    viewer.present(&mut scene).unwrap();
    assert_eq!(viewer.selected(), 4);
    scene.log.clear();
    viewer.enter(0, true, true);
    viewer.present(&mut scene).unwrap();
    assert_eq!(scene.log, ["background", "advance"]);
}

#[cfg(test)]
mod lifecycle {
    use super::*;
    use crate::playlist::{self, Art, Queue};

    struct Viewer {
        log: Vec<String>,
        songs: Queue,
        camera: bool,
        autoplay: bool,
        webcam: bool,
        stage: bool,
        fallback: Option<Song>,
        selected: Option<Song>,
    }

    impl Default for Viewer {
        fn default() -> Self {
            Self {
                log: vec![],
                songs: playlist::Queue::default(),
                camera: true,
                autoplay: false,
                webcam: true,
                stage: true,
                fallback: None,
                selected: None,
            }
        }
    }

    impl Host for Viewer {
        fn queue(&self) -> &Queue {
            &self.songs
        }
        fn timeout(&self) -> Result<u32, String> {
            Ok(if self.autoplay { 0 } else { 5 })
        }
        fn flag(&self, key: &str) -> Result<bool, String> {
            match key {
                "graphic/webcam" => Ok(self.webcam),
                "game/autoplay" => Ok(self.autoplay),
                _ => panic!("unexpected setting {key}"),
            }
        }
        fn progress(&mut self, message: &str, value: f32) -> ScreenResult {
            assert_eq!(
                value,
                if message == "Initializing webcam..." {
                    0.1
                } else {
                    0.2
                }
            );
            self.log.push(message.into());
            Ok(())
        }
        fn camera_enabled(&self) -> bool {
            self.camera
        }
        fn update(&mut self, _: &mut Art, change: ArtUpdate) -> ScreenResult {
            let action = match change {
                ArtUpdate::Camera => {
                    self.log.push("open".into());
                    return Err("camera unavailable".into());
                }
                ArtUpdate::Graphics => "load",
                ArtUpdate::ReleaseTheme => "theme",
                ArtUpdate::ReleaseSources => "sources",
            };
            self.log.push(action.into());
            Ok(())
        }
        fn pause(&mut self) {
            self.log.push("pause".into());
        }
        fn translate(&self, key: &str) -> std::io::Result<String> {
            Ok(key.to_owned())
        }
        fn has_stage(&self) -> bool {
            self.stage
        }
        fn fallback_song(&mut self) -> ScreenResult<Option<Song>> {
            self.log.push("clear".into());
            Ok(self.fallback.take())
        }
        fn select(&mut self, song: Song) {
            self.log.push("song".into());
            self.selected = Some(song);
        }
        fn activate(&mut self, screen: ScreenId) {
            self.log.push(screen.name().into());
        }
    }

    fn song(title: &str) -> Song {
        let mut chart = crate::library::empty_chart(0);
        chart.info.artist = "artist".into();
        chart.info.title = title.into();
        chart.set_cached_duration(3.75);
        Song::new(chart)
    }

    #[test]
    fn playlist_titles_identify_each_request_without_changing_the_song() -> ScreenResult {
        let queue = playlist::Queue::default();
        let track = song("Track");
        queue.push_request(track.clone(), Some("Nina & Leo".into()));
        queue.push(track);
        let mut snapshot = queue.snapshot();
        snapshot.confirmed = 1;
        let labels = super::titles(&snapshot, 5, |s| Ok(s.to_owned()))?;
        let frame = MenuFrame {
            layout: Default::default(),
            titles: &labels,
            captions: &[],
            selected: 0,
        };
        assert_eq!(
            frame.columns(0),
            ("#1: [Nina & Leo] artist - Track", Some("00:00"))
        );
        assert_eq!(frame.columns(1), ("#2: artist - Track", Some("~00:08")));
        assert_eq!(frame.columns(2), ("View more options", None));
        Ok(())
    }

    #[test]
    fn keeps_loading_after_camera_failure_and_leaves_in_order() -> ScreenResult {
        let mut host = Viewer::default();
        let mut list = playlist::list();
        let mut art = playlist::art();
        host.songs.push(song("first"));
        host.songs.push(song("second"));
        list.start(&mut host, &mut art)?;
        assert_eq!(
            host.log,
            [
                "Initializing webcam...",
                "open",
                "pause",
                "Loading song timestamps...",
                "load"
            ]
        );
        assert!(list.titles()[1].starts_with("#2: artist - second 00:08"));
        host.log.clear();
        list.leave(&mut host, &mut art)?;
        assert_eq!(host.log, ["theme", "pause", "sources"]);
        host.log.clear();
        host.camera = false;
        list.start(&mut host, &mut art)?;
        assert_eq!(
            host.log,
            [
                "Initializing webcam...",
                "pause",
                "Loading song timestamps...",
                "load"
            ]
        );
        list.leave(&mut host, &mut art)?;
        host.log.clear();
        host.camera = true;
        host.songs.clear();
        list.start(&mut host, &mut art)?;
        assert_eq!(
            host.log,
            [
                "Initializing webcam...",
                "open",
                "pause",
                "Songs",
                "Loading song timestamps...",
                "load"
            ]
        );
        list.leave(&mut host, &mut art)?;
        host.log.clear();
        host.autoplay = true;
        host.webcam = false;
        list.start(&mut host, &mut art)?;
        assert_eq!(
            host.log,
            [
                "Initializing webcam...",
                "pause",
                "Loading song timestamps...",
                "load"
            ]
        );
        host.log.clear();
        for _ in 0..2 {
            list.dispatch(&mut host, NavButton::Start, NavMenu::None)?;
        }
        assert_eq!(host.log, ["clear", "Songs"]);
        list.leave(&mut host, &mut art)
    }

    #[test]
    fn emptying_the_queue_during_countdown_respects_disabled_autoplay() -> ScreenResult {
        let mut host = Viewer {
            fallback: Some(song("random")),
            ..Viewer::default()
        };
        host.songs.push(song("queued"));
        let mut list = playlist::list();
        list.start(&mut host, &mut playlist::art())?;
        host.log.clear();
        assert!(host.songs.remove(0));
        host.songs.notify_edit();
        assert!(!play_next(&mut host)?);
        assert_eq!(host.log, ["Songs"]);
        assert!(host.selected.is_none());
        Ok(())
    }

    #[test]
    fn only_a_ready_stage_consumes_the_queue_before_fallback() -> ScreenResult {
        let mut host = Viewer {
            stage: false,
            autoplay: true,
            fallback: Some(song("random")),
            ..Viewer::default()
        };
        host.songs.push(song("queued"));
        assert!(!play_next(&mut host)?);
        assert!(host.log.is_empty());
        assert_eq!(host.songs.size(), 1);
        host.stage = true;
        assert!(play_next(&mut host)?);
        assert_eq!(host.selected.take().unwrap().read().info.title, "queued");
        assert!(play_next(&mut host)?);
        assert_eq!(host.selected.take().unwrap().read().info.title, "random");
        assert_eq!(host.log, ["song", "Sing", "clear", "song", "Sing"]);
        Ok(())
    }
}
