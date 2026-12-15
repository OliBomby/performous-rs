//! Between-song screen. Menu labels describe a single queue snapshot.
//! Deferred edits take effect after drawing the old menu and before covers.
use super::{
    List,
    art::ArtUpdate,
    covers,
    ffi::{Caption, Choice, Schedule, Update},
};
use crate::{
    input::ffi::{NavButton, NavMenu},
    menu::ffi::PanelHost,
    settings::ffi::Item,
};
type Song = cxx::SharedPtr<super::ffi::Chart>;
use std::pin::Pin;

type ScreenResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(crate) trait Host {
    fn queue(&self) -> &super::Queue;
    fn timeout(&self) -> Result<u32, String>;
    fn flag(&self, key: &str) -> Result<bool, String>;
    fn progress(&mut self, message: &str, value: f32) -> ScreenResult;
    fn camera_enabled(&self) -> bool;
    fn update(&mut self, art: &mut super::Art, change: ArtUpdate) -> ScreenResult;
    fn pause(&mut self);
    fn translate(&self, key: &str) -> Result<String, cxx::Exception>;
    fn duration(&self, song: &Song) -> Result<f64, cxx::Exception>;
    fn has_stage(&self) -> Result<bool, String>;
    fn fallback_song(&mut self) -> ScreenResult<Option<Song>>;
    fn select(&mut self, song: Song);
    fn activate(&mut self, name: &str) -> ScreenResult;

    fn open_camera(&mut self, art: &mut super::Art) -> ScreenResult<bool> {
        if !self.flag("graphic/webcam")? || !self.camera_enabled() {
            return Ok(false);
        }
        self.update(art, ArtUpdate::Camera)?;
        Ok(true)
    }
}

impl Host for Pin<&mut PanelHost> {
    fn queue(&self) -> &super::Queue {
        self.as_ref().get_ref().queue()
    }
    fn timeout(&self) -> Result<u32, String> {
        self.painter()
            .settings()
            .read("game/playlist_screen_timeout", Item::count)
            .map(u32::from)
    }
    fn flag(&self, key: &str) -> Result<bool, String> {
        self.painter().settings().read(key, Item::flag)
    }
    fn progress(&mut self, message: &str, value: f32) -> ScreenResult {
        let message = self.painter().translate(message)?;
        Ok(self.as_mut().progress(&message, value)?)
    }
    fn camera_enabled(&self) -> bool {
        self.as_ref().get_ref().camera_enabled()
    }
    fn update(&mut self, art: &mut super::Art, change: ArtUpdate) -> ScreenResult {
        art.apply(change, self.painter())
    }
    fn pause(&mut self) {
        self.audio().toggle_pause();
    }
    fn translate(&self, key: &str) -> Result<String, cxx::Exception> {
        self.painter().translate(key)
    }
    fn duration(&self, song: &Song) -> Result<f64, cxx::Exception> {
        self.as_ref().get_ref().duration(song)
    }
    fn has_stage(&self) -> Result<bool, String> {
        self.views().has_stage()
    }
    fn fallback_song(&mut self) -> ScreenResult<Option<Song>> {
        let frame = self.as_mut().browse()?;
        frame.songs.search(frame.access, "")?;
        Ok(frame.songs.playlist_song(crate::platform::random::index))
    }
    fn select(&mut self, song: Song) {
        self.as_mut().playing().select_song(song);
    }
    fn activate(&mut self, name: &str) -> ScreenResult {
        Ok(self.views().activate(name)?)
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
        _ => ("", ""),
    }
}

fn play_next(host: &mut impl Host) -> ScreenResult<bool> {
    if !host.has_stage()? {
        return Ok(false);
    }
    let mut next = host.queue().take(0);
    if next.is_null() {
        let Some(song) = host.fallback_song()? else {
            host.activate("Songs")?;
            return Ok(false);
        };
        next = song;
    }
    host.select(next);
    host.activate("Sing")?;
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
            host.activate("Songs")?;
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
        self.rebuild(screen_titles(host)?);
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
            Update::Play => {
                host.select(selection.song);
                host.activate("Sing")?;
            }
            Update::Shuffle | Update::Rebuild => {
                if selection.update == Update::Shuffle {
                    host.queue().shuffle()?;
                }
                self.refresh(host)?;
            }
            Update::Browse => host.activate("Songs")?,
            _ => {}
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        host: Pin<&mut PanelHost>,
        art: &mut super::Art,
        painter: &super::ffi::Painter,
        window: Pin<&mut super::ffi::Window>,
        choices: &mut crate::assets::Backgrounds,
    ) -> ScreenResult {
        self.present(&mut Canvas {
            host,
            art,
            painter,
            window,
            choices,
        })
    }

    fn present(&mut self, scene: &mut impl Presentation) -> ScreenResult {
        scene.paint(Layer::Background)?;
        // A successful advance draws the last frame of the outgoing screen.
        if self.expired() && !scene.advance()? {
            return Ok(());
        }
        scene.paint(Layer::Camera)?;
        scene.paint(Layer::Menu(&super::ffi::MenuFrame {
            layout: self.layout(),
            titles: self.titles(),
            captions: if self.choices().is_empty() {
                &[]
            } else {
                &self.captions
            },
            selected: self.selected() as usize,
        }))?;
        if scene.queue().take_edit() {
            self.rebuild(scene.titles()?);
        }
        let songs = scene.queue().snapshot();
        scene.paint(Layer::Covers(&songs, covers(songs.items.len())))
    }
}

fn titles(
    queue: &super::Queue,
    timeout: u32,
    duration: impl Fn(&cxx::SharedPtr<super::ffi::Chart>) -> Result<f64, cxx::Exception>,
    translate: impl Fn(&str) -> Result<String, cxx::Exception>,
) -> ScreenResult<Vec<String>> {
    let songs = queue.snapshot();
    let mut schedule = Schedule::default();
    let mut titles = Vec::with_capacity(songs.items.len() + 1);
    for (i, entry) in songs.items.iter().enumerate() {
        let duration = duration(&entry.song)?;
        let info = &entry.song.info;
        let caption = schedule.caption(i as u32 + 1, &info.artist, &info.title, duration, timeout);
        titles.push(translate(&caption)?);
    }
    titles.push(translate("View more options")?);
    Ok(titles)
}

fn screen_titles(host: &impl Host) -> ScreenResult<Vec<String>> {
    titles(
        host.queue(),
        host.timeout()?,
        |song| host.duration(song),
        |s| host.translate(s),
    )
}

enum Layer<'a> {
    Background,
    Camera,
    Menu(&'a super::ffi::MenuFrame<'a>),
    Covers(&'a super::ffi::Snapshot, super::Covers),
}

trait Presentation {
    fn queue(&self) -> &super::Queue;
    fn advance(&mut self) -> ScreenResult<bool>;
    fn titles(&self) -> ScreenResult<Vec<String>>;
    fn paint(&mut self, layer: Layer<'_>) -> ScreenResult;
}

struct Canvas<'a> {
    host: Pin<&'a mut PanelHost>,
    art: &'a mut super::Art,
    painter: &'a super::ffi::Painter,
    window: Pin<&'a mut super::ffi::Window>,
    choices: &'a mut crate::assets::Backgrounds,
}

impl Presentation for Canvas<'_> {
    fn queue(&self) -> &super::Queue {
        self.host.queue()
    }
    fn advance(&mut self) -> ScreenResult<bool> {
        play_next(&mut self.host)
    }
    fn titles(&self) -> ScreenResult<Vec<String>> {
        screen_titles(&self.host)
    }

    fn paint(&mut self, layer: Layer<'_>) -> ScreenResult {
        let window = self.window.as_mut();
        let painter = self.painter;
        match layer {
            Layer::Background => self.art.background(painter, window, self.choices),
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
fn edits_change_covers_one_frame_before_the_titles() {
    struct Frame {
        queue: Box<super::Queue>,
        log: Vec<String>,
    }
    impl Frame {
        fn add(&self, title: &str) {
            let mut song = crate::library::empty_chart(0);
            song.info.artist = "artist".into();
            song.info.title = title.into();
            self.queue.push(cxx::SharedPtr::new(song));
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
        fn titles(&self) -> ScreenResult<Vec<String>> {
            titles(self.queue(), 5, |_| Ok(3.75), |label| Ok(label.to_owned()))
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
                    assert_eq!(positions.count, songs.items.len());
                    self.log.push(format!("covers {}", positions.count));
                }
            }
            Ok(())
        }
    }
    let mut scene = Frame {
        queue: super::new_queue(),
        log: Vec::new(),
    };
    let mut viewer = super::list();
    scene.add("first");
    scene.add("second");
    viewer.enter(5, false, false);
    viewer.rebuild(scene.titles().unwrap());
    scene.add("third");
    scene.queue.notify_edit();
    viewer.present(&mut scene).unwrap();
    assert_eq!(
        scene.log,
        [
            "background",
            "camera",
            "#1: artist - first +00:00:00",
            "#2: artist - second +00:00:08",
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
            "#1: artist - first +00:00:00",
            "#2: artist - second +00:00:08",
            "#3: artist - third +00:00:17",
            "View more options",
            "covers 3"
        ]
    );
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
        songs: Box<Queue>,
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
                songs: playlist::new_queue(),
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
        fn translate(&self, key: &str) -> Result<String, cxx::Exception> {
            Ok(key.to_owned())
        }
        fn duration(&self, _: &Song) -> Result<f64, cxx::Exception> {
            Ok(3.75)
        }
        fn has_stage(&self) -> Result<bool, String> {
            Ok(self.stage)
        }
        fn fallback_song(&mut self) -> ScreenResult<Option<Song>> {
            self.log.push("clear".into());
            Ok(self.fallback.take())
        }
        fn select(&mut self, song: Song) {
            self.log.push("song".into());
            self.selected = Some(song);
        }
        fn activate(&mut self, name: &str) -> ScreenResult {
            self.log.push(name.into());
            Ok(())
        }
    }

    fn song(title: &str) -> Song {
        let mut chart = crate::library::empty_chart(0);
        chart.info.artist = "artist".into();
        chart.info.title = title.into();
        Song::new(chart)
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
        assert!(list.titles()[1].starts_with("#2: artist - second +00:00:08"));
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
            list.dispatch(&mut host, NavButton::START, NavMenu::NONE)?;
        }
        assert_eq!(host.log, ["clear", "Songs"]);
        list.leave(&mut host, &mut art)
    }

    #[test]
    fn only_a_ready_stage_consumes_the_queue_before_fallback() -> ScreenResult {
        let mut host = Viewer {
            stage: false,
            fallback: Some(song("random")),
            ..Viewer::default()
        };
        host.songs.push(song("queued"));
        assert!(!play_next(&mut host)?);
        assert!(host.log.is_empty());
        assert_eq!(host.songs.size(), 1);
        host.stage = true;
        assert!(play_next(&mut host)?);
        assert_eq!(host.selected.take().unwrap().info.title, "queued");
        assert!(play_next(&mut host)?);
        assert_eq!(host.selected.take().unwrap().info.title, "random");
        assert_eq!(host.log, ["song", "Sing", "clear", "song", "Sing"]);
        Ok(())
    }
}
