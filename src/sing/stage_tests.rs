//! Stage driver regression cases. A recording surface checks frame order
//! and checks the live audio and input state at each transition.
use super::{host::Host, *};
use crate::game::ScreenId;
use crate::{
    charts, input,
    library::{Song, empty_chart, types::LoadPass},
    playback, playlist,
    playlist::PlayMode,
    settings,
};
use std::cell::RefCell;

impl StagePass<'_> {
    pub fn layer(&self) -> &'static str {
        match self {
            Self::Backdrop(_) => "backdrop",
            Self::Help(_) => "help",
            Self::Singers(_) => "singers",
            Self::Timer(_) => "timer",
            Self::Results => "results",
            Self::InstrumentMenus => "instruments",
            Self::Menu => "menu",
            Self::Title => "title",
        }
    }
}

struct Driver {
    events: RefCell<Vec<String>>,
    sound: Box<Output>,
    current: playlist::NowPlaying,
    queue: playlist::Queue,
    config: Box<Registry>,
    devices: Router,
    broken: bool,
    gap_ms: i32,
    empty: bool,
    resume_during_mix: bool,
    trace_settings: bool,
}

impl Default for Driver {
    fn default() -> Self {
        let mut config = settings::registry();
        for key in [
            "graphic/video",
            "graphic/webcam",
            "game/autoplay",
            "audio/suppress_center_channel",
            "audio/mute_vocals_track",
            "game/pitch",
            "game/lyric_wrap",
            "game/lyric_shadow",
        ] {
            *config.setup_item(key.into()) = settings::blank_item("bool");
        }
        for key in [
            "game/results_timeout",
            "game/karaoke_mode",
            "game/Textstyle",
            "game/difficulty",
        ] {
            *config.setup_item(key.into()) = settings::blank_item("uint");
        }
        *config.setup_item("audio/video_delay".into()) = settings::blank_item("float");
        config.setting("audio/video_delay").edit().set_decimal(0.1).unwrap();
        config.setting("game/results_timeout").edit().set_count(5).unwrap();
        for key in ["graphic/video", "graphic/webcam"] {
            config.setting(key).edit().set_flag(true).unwrap();
        }
        let mut current = playlist::NowPlaying::default();
        current.select_song(Song::new(empty_chart(0)), PlayMode::Playlist);
        Self {
            events: RefCell::default(),
            sound: playback::output(),
            current,
            queue: playlist::Queue::default(),
            config,
            devices: input::router(),
            broken: false,
            gap_ms: 0,
            empty: false,
            resume_during_mix: false,
            trace_settings: false,
        }
    }
}

impl Driver {
    fn event(&self, name: &str) {
        self.events.borrow_mut().push(name.into());
    }
    fn check(&self, expected: &[&str]) {
        assert_eq!(self.events.take(), expected);
    }
    fn enter(&mut self, stage: &mut Stage) -> StageResult {
        load_stage(stage, self, Start::Enter)
    }
}

impl Host for Driver {
    fn session(&self) -> host::Session<'_> {
        host::Session {
            queue: &self.queue,
            playing: &self.current,
            output: &self.sound,
        }
    }
    fn pause_labels(&self) -> StageResult<types::PauseLabels> {
        Ok(types::PauseLabels::default())
    }
    fn settings(&self) -> &Registry {
        if self.trace_settings {
            self.event("settings");
        }
        &self.config
    }
    fn camera(&mut self, _: &mut Stage) -> StageResult {
        self.event("camera");
        Err("camera unavailable".into())
    }
    fn movie(&mut self, _: &mut Stage) -> StageResult {
        self.event("video");
        Err("video unavailable".into())
    }
    fn graphics(&mut self, _: &mut Stage) -> StageResult {
        self.event("graphics");
        Ok(())
    }
    fn prepare_media(&mut self, _: &mut Stage, _: f64) -> StageResult {
        self.event("prepare");
        Ok(())
    }
    fn vocals(&mut self, stage: &mut Stage, choose: bool) -> StageResult {
        if choose {
            assert!(self.sound.paused());
            assert!(!stage.ready());
        }
        self.event(if choose { "voices" } else { "vocals" });
        Ok(())
    }
    fn grade(&mut self, _: &mut Stage) -> StageResult {
        self.event("grade");
        Ok(())
    }
    fn leave(&mut self, stage: &mut Stage) -> StageResult {
        self.event("leave");
        stage.reset();
        Ok(())
    }
    fn paint(&mut self, _: &mut Stage, pass: &StagePass<'_>) -> StageResult {
        match pass {
            StagePass::Backdrop(time) => assert_eq!(*time, -f64::from(0.1_f32)),
            StagePass::Singers(frame) => {
                assert_eq!(frame.scene.time, -f64::from(0.1_f32) - 0.25);
                assert_eq!(frame.difficulty, 3);
                assert!(frame.pitch && frame.scene.paused && frame.scene.progressive);
                assert_eq!(frame.scene.karaoke, 2);
                assert!(frame.scene.lyric_wrap);
                assert!(frame.scene.lyric_shadow);
                // Simulate a live edit between vocals and the timer.
                self.config.setting("game/karaoke_mode").edit().set_count(0)?;
                self.config.setting("game/autoplay").edit().set_flag(true)?;
            }
            StagePass::Timer(hud) => {
                assert_eq!(hud.scene.playback.time, -f64::from(0.1_f32));
                assert!(!hud.scene.playback.paused);
                assert!(!hud.scene.karaoke);
                assert!(hud.scene.playback.autoplay);
                assert!(hud.scene.playback.playing && hud.scene.microphones);
            }
            StagePass::Help(alpha) => assert_eq!(*alpha, 1.),
            _ => {}
        }
        self.event(pass.layer());
        Ok(())
    }
    fn update_scoring(&mut self) {
        self.event("scoring");
    }
    fn has_microphones(&self) -> bool {
        true
    }
    fn progress(&mut self, stage: &Stage, message: &str, fraction: f32) -> StageResult {
        assert_eq!(stage.ready(), fraction == 1.);
        self.event(&format!("{message}{}", (fraction * 100.) as i32));
        Ok(())
    }
    fn camera_enabled(&self) -> bool {
        true
    }
    fn load(&mut self, _: LoadPass) -> Result<(), String> {
        self.event("notes");
        let mut chart = self.current.edit_stage()?;
        if self.broken {
            chart.warnings = "Could not open song file".into();
            return Err(chart.warnings.clone());
        }
        chart.status = crate::library::types::LoadStatus::Full;
        chart.warnings.clear();
        chart.dance = charts::cached_dance();
        if chart.music.stems.is_empty() {
            chart.music.set_track("Guitar", &[]);
        }
        Ok(())
    }
    fn activate(&mut self, screen: ScreenId) {
        if screen == ScreenId::Players {
            assert_eq!(self.current.score_song(), self.current.stage_song());
        }
        self.event(screen.name());
    }
    fn warning(&mut self, message: &str) -> StageResult {
        self.event(message);
        Ok(())
    }
    fn label(&self, name: &str) -> StageResult<String> {
        self.event(name);
        Ok(name.into())
    }
    fn mix(&mut self, stage: &mut Stage, mute: bool) -> StageResult {
        let host = self;
        if host.resume_during_mix {
            host.sound.pause(false);
        }
        host.event("mix");
        host.sound.mix_stage(stage, &*host.current.stage_chart()?, mute);
        Ok(())
    }
    fn router(&mut self) -> &mut Router {
        self.event("join");
        &mut self.devices
    }
    fn join_hint(&mut self, message: &str) {
        self.event(message);
    }
    fn painter(&self) -> StageResult<&Painter> {
        panic!("unexpected player creation")
    }
    fn band_canvas(&mut self) -> StageResult<BandCanvas<'_>> {
        panic!("unexpected instrument draw")
    }
    fn empty_results(&mut self, _: &Stage) -> bool {
        self.empty
    }
    fn mark_broken(&mut self, broken: bool) {
        self.event(if broken { "broken" } else { "restored" });
    }
    fn song_gap_ms(&self) -> StageResult<i32> {
        Ok(self.gap_ms)
    }
    fn save_song_gap(&mut self, gap_ms: i32) -> StageResult {
        self.gap_ms = gap_ms;
        Ok(())
    }
    fn begin_entry(&mut self) {
        self.event("player song");
        self.current.begin_entry();
    }
    fn notice(&mut self, message: &str) {
        self.event(message);
    }
    fn flash(&mut self, key: &str) -> StageResult {
        if key == "game/karaoke_mode" {
            assert_eq!(self.config.setting(key).get().count().unwrap(), 1);
        }
        self.event(&format!("flash {key}"));
        Ok(())
    }
}

#[test]
fn aborts_with_warning_then_loads_instruments_after_camera_and_video_failures() -> StageResult {
    let mut host = Driver {
        broken: true,
        ..Default::default()
    };
    let mut stage = stage();
    host.current.edit_stage()?.video.bytes.push(b'v');
    host.enter(&mut stage)?;
    assert!(!stage.ready());
    host.check(&[
        "Initializing webcam...10",
        "camera",
        "Loading video...20",
        "video",
        "graphics",
        "Loading song...40",
        "notes",
        "Songs",
        "Song contains broken tracks!",
        "Song contains broken tracks!\n\nCould not open song file",
    ]);
    host.broken = false;
    host.config.setting("graphic/video").edit().set_flag(false).unwrap();
    host.enter(&mut stage)?;
    assert!(stage.ready());
    host.check(&[
        "Initializing webcam...10",
        "camera",
        "Loading video...20",
        "graphics",
        "Loading song...40",
        "notes",
        "Guitar",
        "Instrumental",
        "Loading menu...70",
        "voices",
        "Loading complete100",
    ]);
    Ok(())
}

#[test]
fn controller_input_requires_a_ready_stage_and_a_playable_chart() -> StageResult {
    let mut host = Driver::default();
    let mut scene = stage();
    assert!(!scene.ready());
    host.enter(&mut scene)?;
    scene.set_menu(false);
    assert!(scene.controller_events(&*host.current.stage_chart()?, false));
    assert!(!scene.controller_events(&*host.current.stage_chart()?, true));
    scene.set_menu(true);
    assert!(!scene.controller_events(&*host.current.stage_chart()?, false));
    scene.set_menu(false);
    host.current.edit_stage()?.dance.tracks.clear();
    assert!(!scene.controller_events(&*host.current.stage_chart()?, false));
    scene.reset();
    assert!(!scene.ready());
    Ok(())
}

#[test]
fn cycle_audio_selects_one_mix_per_press_and_wraps_to_the_chart() -> StageResult {
    let dir = tempfile::tempdir()?;
    let mut host = Driver::default();
    let mut stage = stage();
    let desktop = crate::game::desktop();
    let mut key = desktop.screen_input(0x300, 5, 0x40, 0xc0, &[]);
    for (name, file) in [
        ("background", "main.aac"),
        ("Instrumental", "instrumental.aac"),
        ("Vocals", "isolated.aac"),
        ("", "off-vocal.aac"),
        ("", "another.AAC"),
        ("", "preview.aac"),
    ] {
        let path = dir.path().join(file);
        std::fs::copy("tests/replays/channel-change.aac", &path)?;
        if !name.is_empty() {
            host.current
                .edit_stage()?
                .music
                .set_track(name, path.as_os_str().as_encoded_bytes());
        }
    }
    std::fs::write(dir.path().join("broken.ogg"), b"broken")?;
    host.enter(&mut stage)?;
    let start = std::time::Instant::now();
    while !host.sound.pending_mixes_discovered() {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    host.events.take();
    stage.set_menu(true);
    stage_input(&mut stage, &mut host, &key)?;
    stage.set_menu(false);
    stage_input(&mut stage, &mut host, &key)?;
    key.repeat = true;
    stage_input(&mut stage, &mut host, &key)?;
    key.repeat = false;
    for _ in 0..3 {
        stage_input(&mut stage, &mut host, &key)?;
    }
    host.check(&["instrumental.aac", "another.AAC", "off-vocal.aac", "main.aac"]);
    assert!(host.sound.paused());
    assert!(!host.option("audio/mute_vocals_track")?);
    host.sound
        .play_files(&host.current.stage_chart()?.music, true, false, 0., 0.)?;
    assert_eq!(host.sound.cycle_audio(), None);
    Ok(())
}

#[test]
fn shortcuts_wait_for_entry_and_edit_before_flash_and_restart() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    let desktop = crate::game::desktop();
    let key = |code| desktop.screen_input(0x300, code, 0x40, 0xc0, &[]);
    stage_input(&mut stage, &mut host, &key(14))?;
    host.check(&[]);
    host.enter(&mut stage)?;
    stage.set_menu(false);
    host.events.take();
    stage_input(&mut stage, &mut host, &key(14))?;
    assert_eq!(host.config.setting("game/karaoke_mode").get().count().unwrap(), 1);
    stage_input(&mut stage, &mut host, &key(4))?;
    assert!(host.option("graphic/webcam")?);
    stage_input(&mut stage, &mut host, &key(74))?;
    host.current.edit_stage()?.dance.tracks.clear();
    stage_input(&mut stage, &mut host, &key(74))?;
    stage_input(&mut stage, &mut host, &key(21))?;
    assert!(stage.ready());
    host.check(&[
        "flash game/karaoke_mode",
        "camera",
        "join",
        "leave",
        "notes",
        "restored",
        "Initializing webcam...10",
        "camera",
        "Loading video...20",
        "graphics",
        "Loading song...40",
        "notes",
        "Guitar",
        "Instrumental",
        "Loading menu...70",
        "voices",
        "Loading complete100",
    ]);
    Ok(())
}

fn start() -> Action {
    use input::types::{NavMenu, Source, SourceType};
    Action {
        source: Source {
            kind: SourceType::None,
            device: 0,
            channel: 0,
        },
        device: DevType::Generic,
        button: NavButton::Start,
        menu: NavMenu::None,
        time: 0,
        repeat: 0,
    }
}

#[test]
fn pause_menu_tracks_requests_added_and_removed_during_a_song() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    stage.set_menu(false);
    let pause = Action {
        button: NavButton::Pause,
        ..start()
    };
    for (mode, queued, autoplay, skip) in [
        (PlayMode::Playlist, true, false, true),
        (PlayMode::Playlist, false, false, false),
        (PlayMode::Playlist, false, true, true),
        (PlayMode::Direct, true, true, true),
        (PlayMode::Direct, false, true, false),
    ] {
        host.current.select_song(Song::new(empty_chart(0)), mode);
        if queued {
            host.queue.push(Song::new(empty_chart(1)));
        } else {
            host.queue.clear();
        }
        let state = Playback {
            time: 10.,
            autoplay,
            ..Default::default()
        };
        stage_action(&mut stage, &mut host, state, &pause, 5)?;
        assert!(stage.menu_open());
        assert_eq!(
            stage.rows().iter().any(|row| row.action == types::MenuAction::Skip),
            skip
        );
        select_menu(&mut stage, &mut host, false)?;
        host.sound.pause(false);
    }
    Ok(())
}

#[test]
fn pause_selection_marks_only_aborted_songs_as_broken() -> StageResult {
    let mut host = Driver::default();
    for (index, events) in [&[][..], &["Sing"], &["Playlist"], &["broken", "Songs"], &["Songs"]]
        .into_iter()
        .enumerate()
    {
        let mut stage = stage();
        stage.pause_options(true, types::PauseLabels::default());
        for _ in 0..index {
            stage.move_menu(types::Command::Next);
        }
        select_menu(&mut stage, &mut host, false)?;
        host.check(events);
    }
    Ok(())
}

#[test]
fn results_keep_the_graded_song_for_player_entry() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    assert!(playlist::NowPlaying::default().stage_chart().is_err());
    let graded = Song::new(empty_chart(42));
    host.current.select_song(graded.clone(), PlayMode::Playlist);
    let state = Playback {
        results: true,
        playing: true,
        ..Default::default()
    };
    stage_action(&mut stage, &mut host, state, &start(), 5)?;
    host.check(&[]);
    assert!(host.current.score_song().is_err());
    assert!(host.current.score_chart().is_err());
    stage_action(&mut stage, &mut host, state, &start(), 5)?;
    assert_eq!(host.current.score_song()?, &graded);
    host.check(&["player song", "Players"]);
    host.current.select_song(Song::new(empty_chart(77)), PlayMode::Playlist);
    host.config.setting("game/karaoke_mode").edit().set_count(1).unwrap();
    stage_action(&mut stage, &mut host, state, &start(), 5)?;
    host.check(&["Playlist"]);
    assert_eq!(host.current.score_song()?, &graded);
    assert_eq!(host.current.stage_chart()?.random_index, 77);
    assert!(std::ptr::eq(&host.current.score_chart()?.vocals, &graded.read().vocals));
    Ok(())
}

#[test]
fn join_and_pause_use_the_original_button_and_playback_state() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    host.current.edit_stage()?.dance = charts::cached_dance();
    let mut event = Action {
        device: DevType::DancePad,
        ..start()
    };
    let state = Playback {
        time: 8.,
        ..Default::default()
    };
    stage_action(&mut stage, &mut host, state, &event, 5)?;
    event.repeat = 1;
    stage_action(&mut stage, &mut host, state, &event, 5)?;
    host.check(&["join"]);
    event = Action {
        button: NavButton::Pause,
        ..start()
    };
    host.sound.pause(false);
    stage_action(&mut stage, &mut host, state, &event, 5)?;
    assert!(host.sound.paused());
    assert!(stage.menu_open());
    Ok(())
}

#[test]
fn direct_play_returns_to_the_browser_unless_a_request_is_waiting() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    host.config.setting("game/autoplay").edit().set_flag(true)?;
    host.config.setting("game/karaoke_mode").edit().set_count(1)?;
    host.current.select_song(Song::new(empty_chart(1)), PlayMode::Direct);
    let scene = Scene {
        karaoke: true,
        ..Default::default()
    };
    let hud = stage.hud(&*host.current.stage_chart()?, scene);

    frame::finish_stage(&mut stage, &mut host, &hud)?;
    host.check(&["Songs"]);
    host.queue.push_request(Song::new(empty_chart(2)), Some("Guest".into()));
    frame::finish_stage(&mut stage, &mut host, &hud)?;
    host.check(&["Playlist"]);
    host.queue.clear();
    advance(&mut host)?;
    host.check(&["Songs"]);

    host.config.setting("game/karaoke_mode").edit().set_count(0)?;
    advance(&mut host)?;
    host.check(&["player song", "Players"]);
    assert_eq!(host.current.after_song(&host.queue), ScreenId::Songs);
    Ok(())
}

#[test]
fn results_precede_menus_and_exit_skips_overlays() -> StageResult {
    let mut host = Driver {
        trace_settings: true,
        ..Default::default()
    };
    let mut stage = stage();
    let mut scene = Scene::default();
    let draw = |stage: &mut Stage, host: &mut Driver, scene: Scene| {
        let hud = stage.hud(&*host.current.stage_chart()?, scene);
        frame::finish_stage(stage, host, &hud)
    };
    stage.set_menu(true);
    draw(&mut stage, &mut host, scene)?;
    host.check(&["settings", "grade", "instruments", "menu", "title"]);
    host.trace_settings = false;
    scene.playback.results = true;
    scene.playback.playing = true;
    draw(&mut stage, &mut host, scene)?;
    host.check(&["results", "instruments", "menu", "title"]);
    host.empty = true;
    stage.set_menu(false);
    draw(&mut stage, &mut host, scene)?;
    host.check(&["instruments", "title"]);
    scene.playback.playing = false;
    draw(&mut stage, &mut host, scene)?;
    host.check(&["player song", "Players"]);
    scene.playback.results = false;
    scene.karaoke = true;
    draw(&mut stage, &mut host, scene)?;
    host.check(&["Playlist"]);
    Ok(())
}

#[test]
fn samples_pause_before_and_after_the_instrument_mix() -> StageResult {
    let mut host = Driver {
        gap_ms: 250,
        ..Driver::default()
    };
    let mut stage = stage();
    prepare_stage(&mut stage, &mut host)?;
    render_stage(&mut stage, &mut host)?;
    host.check(&[]);
    host.enter(&mut stage)?;
    assert!(host.sound.update(true));
    stage.set_menu(false);
    host.sound.pause(true);
    for (name, value) in [("game/karaoke_mode", 2), ("game/Textstyle", 1), ("game/difficulty", 3)] {
        host.config.setting(name).edit().set_count(value).unwrap();
    }
    host.config.setting("game/pitch").edit().set_flag(true).unwrap();
    host.config.setting("game/lyric_wrap").edit().set_flag(true).unwrap();
    host.resume_during_mix = true;
    let desktop = crate::game::desktop();
    let toggle = desktop.screen_input(0x300, 15, 0x40, 0xc0, &[]);
    stage_input(&mut stage, &mut host, &toggle)?;
    host.events.take();
    prepare_stage(&mut stage, &mut host)?;
    render_stage(&mut stage, &mut host)?;
    host.check(&[
        "join",
        "prepare",
        "backdrop",
        "mix",
        "scoring",
        "singers",
        "timer",
        "instruments",
        "title",
    ]);
    Ok(())
}

#[test]
fn instrument_help_precedes_mixing_only_on_controller_charts() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    play_stage(&mut stage, &mut host, -1.)?;
    assert!(host.current.stage_chart()?.music.stems.is_empty());
    host.current.edit_stage()?.dance = charts::cached_dance();
    play_stage(&mut stage, &mut host, -1.)?;
    play_stage(&mut stage, &mut host, -0.5)?;
    host.check(&["mix", "help", "mix", "mix"]);
    Ok(())
}

#[test]
fn failed_music_open_returns_to_songs_and_allows_the_next_song() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    host.current
        .edit_stage()?
        .music
        .set_track("MAIN", b"missing\0audio.ogg");
    host.enter(&mut stage)?;
    assert!(!stage.ready());
    assert!(!host.sound.paused());
    let events = host.events.take();
    assert!(events.iter().any(|e| e == "Songs"));
    assert!(!events.iter().any(|e| e == "voices"));
    assert_eq!(events.last().unwrap(), "Song contains broken tracks!");
    leave_stage(&mut stage, &mut host)?;
    host.current.edit_stage()?.music.stems.clear();
    host.enter(&mut stage)?;
    assert!(stage.ready());
    Ok(())
}

#[test]
fn failure_after_leaving_for_reload_cannot_strand_the_stage() -> StageResult {
    for broken_chart in [true, false] {
        let mut host = Driver::default();
        let mut stage = stage();
        host.enter(&mut stage)?;
        stage.set_menu(false);
        host.events.take();
        host.broken = broken_chart;
        host.current
            .edit_stage()?
            .music
            .set_track("MAIN", b"missing\0audio.ogg");
        let desktop = crate::game::desktop();
        let reload = desktop.screen_input(0x300, 21, 0x40, 0xc0, &[]);
        stage_input(&mut stage, &mut host, &reload)?;
        assert!(!stage.ready());
        assert!(!host.sound.paused());
        assert!(host.events.take().iter().any(|e| e == "Songs"));
    }
    Ok(())
}

#[test]
fn gameplay_panic_discards_the_stage_and_allows_another_song() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    host.enter(&mut stage)?;
    assert!(stage.ready());
    host.events.take();
    run_stage(&mut stage, &mut host, |stage, host| {
        stage.clock = "partial".into();
        host.sound.pause(true);
        panic!("gameplay failure");
    })?;
    assert!(!stage.ready());
    assert!(stage.clock.is_empty());
    assert!(!host.sound.paused());
    assert!(host.events.take().iter().any(|e| e == "Songs"));
    leave_stage(&mut stage, &mut host)?;
    host.enter(&mut stage)?;
    assert!(stage.ready());
    Ok(())
}

#[test]
fn song_gap_shortcuts_adjust_the_live_chart_and_reset_to_file_timing() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    let desktop = crate::game::desktop();
    let key = |code, modifiers| desktop.screen_input(0x300, code, modifiers, 0xc0, &[]);
    host.enter(&mut stage)?;
    host.events.take();
    stage.set_menu(true);
    stage_input(&mut stage, &mut host, &key(63, 0x40))?;
    stage.set_menu(false);
    stage_input(&mut stage, &mut host, &key(62, 0))?;
    host.check(&[]);

    assert!(host.sound.update(true));
    let scoring = host.sound.position_reader();
    let media = host.sound.stage_progress().unwrap();
    stage_input(&mut stage, &mut host, &key(62, 0x40))?;
    host.check(&["Song timing", "Song timing -10 ms"]);
    assert_eq!(host.sound.chart_position(), 0.01);
    stage_input(&mut stage, &mut host, &key(63, 0x41))?;
    host.check(&["Song timing", "Song timing +90 ms"]);
    assert_eq!(host.gap_ms, 90);
    assert_eq!(scoring(), (-0.09, -5.09));
    assert_eq!(host.sound.stage_progress(), Some(media));
    assert!(host.sound.paused());

    stage_input(&mut stage, &mut host, &key(21, 0x40))?;
    assert!(host.sound.update(true));
    assert_eq!(host.sound.chart_position(), -0.09);
    stage.set_notes(vec![Span { begin: 4., end: 5. }]);
    assert_eq!(stage.phase(0., false), Phase::Break);
    assert_eq!(stage.phase(5.05, false), Phase::Normal);
    host.events.take();
    stage.set_menu(false);
    stage_input(&mut stage, &mut host, &key(64, 0x40))?;
    host.check(&["Song timing", "Song timing +0 ms"]);
    assert_eq!(host.gap_ms, 0);
    assert_eq!(scoring(), (0., -5.));
    assert_eq!(stage.phase(5.05, false), Phase::Finished);
    Ok(())
}

#[test]
fn generate_shortcut_reuses_a_late_off_vocal_without_reloading_or_switching() -> StageResult {
    let dir = tempfile::tempdir()?;
    let main = dir.path().join("main.aac");
    std::fs::copy("tests/replays/channel-change.aac", &main)?;
    let mut host = Driver::default();
    host.current
        .edit_stage()?
        .music
        .set_track("background", main.as_os_str().as_encoded_bytes());
    let mut stage = stage();
    host.enter(&mut stage)?;
    stage.set_menu(false);
    let start = std::time::Instant::now();
    while !host.sound.pending_mixes_discovered() {
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(host.sound.cycle_audio(), None);
    let existing = dir.path().join("Off Vocal.AAC");
    std::fs::copy(&main, &existing)?;
    let desktop = crate::game::desktop();
    let mut key = desktop.screen_input(0x300, 5, 0x41, 0xc0, &[]);
    host.events.take();
    key.repeat = true;
    stage_input(&mut stage, &mut host, &key)?;
    host.check(&[]);
    key.repeat = false;
    stage_input(&mut stage, &mut host, &key)?;
    host.check(&["Preparing off-vocal audio…"]);
    loop {
        if let Some(notice) = host.sound.off_vocal_notice() {
            assert_eq!(notice, ("Off-vocal audio ready (Ctrl+B)", false));
            break;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(host.sound.cycle_audio().as_deref(), Some("Off Vocal.AAC"));
    assert_eq!(host.sound.cycle_audio().as_deref(), Some("main.aac"));
    assert_eq!(std::fs::read(main)?, std::fs::read(existing)?);
    assert_eq!(std::fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}
