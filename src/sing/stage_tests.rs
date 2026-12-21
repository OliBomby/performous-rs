//! Stage driver regression cases. A recording surface checks frame order
//! and checks the live audio and input state at each transition.
use super::{host::Host, *};
use crate::{
    charts, input,
    library::{empty_chart, types::LoadPass},
    playback::{self, Singers},
    playlist, settings,
};
use std::cell::RefCell;

struct Driver {
    events: RefCell<Vec<String>>,
    song: Chart,
    sound: Box<Output>,
    current: Box<NowPlaying>,
    config: Box<Registry>,
    singers: Box<Singers>,
    devices: Router,
    broken: bool,
    highscore: bool,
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
        config
            .setting("audio/video_delay")
            .edit()
            .value
            .current
            .decimal = 0.1;
        config
            .setting("game/results_timeout")
            .edit()
            .value
            .current
            .count = 5;
        for key in ["graphic/video", "graphic/webcam"] {
            config.setting(key).edit().value.current.flag = true;
        }
        Self {
            events: RefCell::default(),
            song: empty_chart(0),
            sound: playback::output(),
            current: playlist::now_playing(),
            config,
            singers: playback::singers(),
            devices: input::router(),
            broken: false,
            highscore: false,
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
        let labels = LoadText {
            camera: "C".into(),
            video: "V".into(),
            notes: "N".into(),
            menu: "M".into(),
            complete: "F".into(),
            broken: "broken".into(),
            instrumental: "Instrumental".into(),
        };
        enter(stage, self, &labels)
    }
}

impl Host for Driver {
    fn settings(&self) -> &Registry {
        if self.trace_settings {
            self.event("settings");
        }
        &self.config
    }
    fn chart(&self) -> StageResult<crate::library::ChartRead<'_>> {
        Ok(crate::library::ChartRead::fixture(&self.song))
    }
    fn output(&self) -> &Output {
        &self.sound
    }
    fn update(&mut self, stage: &mut Stage, request: &StageUpdate) -> StageResult {
        self.event(request.operation());
        match request {
            StageUpdate::Camera => return Err("camera unavailable".into()),
            StageUpdate::Movie => return Err("video unavailable".into()),
            StageUpdate::Leave => stage.reset(),
            StageUpdate::ChooseVoices => {
                assert!(self.sound.paused());
                assert!(!stage.ready());
            }
            _ => {}
        }
        Ok(())
    }
    fn paint(&mut self, _: &mut Stage, pass: &StagePass<'_>) -> StageResult {
        match pass {
            StagePass::Singers(frame) => {
                assert_eq!(frame.difficulty, 3);
                assert!(frame.pitch && frame.scene.paused && frame.scene.progressive);
                assert_eq!(frame.scene.karaoke, 2);
                // Simulate a live edit between vocals and the timer.
                self.config
                    .setting("game/karaoke_mode")
                    .edit()
                    .set_count(0)?;
                self.config.setting("game/autoplay").edit().set_flag(true)?;
            }
            StagePass::Timer(hud) => {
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
    fn scoring(&mut self) -> &mut Singers {
        self.event("scoring");
        &mut self.singers
    }
    fn timer_inputs(&self) -> StageResult<TimerInputs<'_>> {
        Ok(TimerInputs {
            chart: crate::library::ChartRead::fixture(&self.song),
            output: &self.sound,
            microphones: 1,
        })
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
        if self.broken {
            self.song.warnings = "Could not open song file".into();
            return Err(self.song.warnings.clone());
        }
        self.song.status = crate::library::types::LoadStatus::Full;
        self.song.warnings.clear();
        self.song.dance = charts::cached_dance();
        if self.song.music.stems.is_empty() {
            self.song.music.set_track("Guitar", &[]);
        }
        Ok(())
    }
    fn activate(&mut self, name: &str) -> StageResult {
        if name == "Players" {
            assert_eq!(
                self.current.score_song().identity(),
                self.current.stage_song().identity()
            );
        }
        self.event(name);
        Ok(())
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
        host.sound.mix_stage(stage, &mut host.song, mute);
        Ok(())
    }
    fn router(&mut self) -> &mut Router {
        self.event("join");
        &mut self.devices
    }
    fn join_hint(&mut self, message: &str) -> StageResult {
        self.event(message);
        Ok(())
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
    fn post_scores(&mut self) -> Result<bool, String> {
        self.event("scores");
        Ok(self.highscore)
    }
    fn playing(&mut self) -> &mut NowPlaying {
        self.event("player song");
        &mut self.current
    }
    fn flash(&mut self, key: &str) -> StageResult {
        if key == "game/karaoke_mode" {
            assert_eq!(self.config.setting(key).get().value.current.count, 1);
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
    host.song.video.bytes.push(b'v');
    host.enter(&mut stage)?;
    assert!(!stage.ready());
    host.check(&[
        "C10",
        "camera",
        "V20",
        "video",
        "graphics",
        "N40",
        "notes",
        "Songs",
        "broken\n\nCould not open song file",
    ]);
    host.broken = false;
    host.config
        .setting("graphic/video")
        .edit()
        .value
        .current
        .flag = false;
    host.enter(&mut stage)?;
    assert!(stage.ready());
    host.check(&[
        "C10", "camera", "V20", "graphics", "N40", "notes", "Guitar", "M70", "voices", "F100",
    ]);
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
    assert_eq!(
        host.config
            .setting("game/karaoke_mode")
            .get()
            .value
            .current
            .count,
        1
    );
    stage_input(&mut stage, &mut host, &key(4))?;
    assert!(host.option("graphic/webcam")?);
    stage_input(&mut stage, &mut host, &key(74))?;
    host.song.dance.tracks.clear();
    stage_input(&mut stage, &mut host, &key(74))?;
    stage_input(&mut stage, &mut host, &key(21))?;
    assert!(stage.ready());
    host.check(&[
        "flash game/karaoke_mode",
        "camera",
        "lyrics",
        "join",
        "leave",
        "notes",
        "restored",
        "Initializing webcam...",
        "Loading video...",
        "Loading song...",
        "Loading menu...",
        "Loading complete",
        "Song contains broken tracks!",
        "Instrumental",
        "Initializing webcam...10",
        "camera",
        "Loading video...20",
        "graphics",
        "Loading song...40",
        "notes",
        "Guitar",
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
            kind: SourceType::NONE,
            device: 0,
            channel: 0,
        },
        device: DevType::GENERIC,
        button: NavButton::START,
        menu: NavMenu::NONE,
        time: 0,
        repeat: 0,
    }
}

#[test]
fn results_preserve_pending_playlist_and_graded_song() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    assert!(host.current.stage_chart().is_err());
    let graded = crate::library::Song::new(empty_chart(42));
    host.current.select_song(graded.clone());
    let state = Playback {
        results: true,
        playing: true,
        ..Default::default()
    };
    stage_action(&mut stage, &mut host, state, &start(), 5)?;
    host.check(&[]);
    assert!(host.current.score_song().is_null());
    assert!(host.current.score_chart().is_err());
    stage_action(&mut stage, &mut host, state, &start(), 5)?;
    assert_eq!(host.current.score_song().identity(), graded.identity());
    host.check(&["scores", "Playlist", "player song", "Players"]);
    host.highscore = true;
    host.current
        .select_song(crate::library::Song::new(empty_chart(77)));
    host.config
        .setting("game/karaoke_mode")
        .edit()
        .value
        .current
        .count = 1;
    stage_action(&mut stage, &mut host, state, &start(), 5)?;
    host.check(&["scores", "Playlist"]);
    assert_eq!(host.current.score_song().identity(), graded.identity());
    assert_eq!(host.current.stage_chart()?.random_index, 77);
    assert!(std::ptr::eq(
        &host.current.score_chart()?.vocals,
        &graded.read().unwrap().vocals
    ));
    Ok(())
}

#[test]
fn join_and_pause_use_the_original_button_and_playback_state() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    host.song.dance = charts::cached_dance();
    let mut event = Action {
        device: DevType::DANCEPAD,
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
        button: NavButton::PAUSE,
        ..start()
    };
    host.sound.pause(false);
    stage_action(&mut stage, &mut host, state, &event, 5)?;
    assert!(host.sound.paused());
    assert!(stage.menu_open());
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
        let hud = stage.hud(&host.song, scene);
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
    host.check(&["scores", "Playlist", "player song", "Players"]);
    scene.playback.results = false;
    scene.karaoke = true;
    draw(&mut stage, &mut host, scene)?;
    host.check(&["Playlist"]);
    Ok(())
}

#[test]
fn samples_pause_before_and_after_the_instrument_mix() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    prepare_stage(&mut stage, &mut host)?;
    render_stage(&mut stage, &mut host)?;
    host.check(&[]);
    host.enter(&mut stage)?;
    stage.set_menu(false);
    host.sound.pause(true);
    for (name, value) in [
        ("game/karaoke_mode", 2),
        ("game/Textstyle", 1),
        ("game/difficulty", 3),
    ] {
        host.config.setting(name).edit().value.current.count = value;
    }
    host.config.setting("game/pitch").edit().value.current.flag = true;
    host.resume_during_mix = true;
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
    assert_eq!(host.song.music.stems.len(), 1);
    assert_eq!(host.song.music.stems[0].name, "Instrumental");
    host.song.dance = charts::cached_dance();
    play_stage(&mut stage, &mut host, -1.)?;
    play_stage(&mut stage, &mut host, -0.5)?;
    host.check(&["mix", "help", "mix", "mix"]);
    Ok(())
}

#[test]
fn failed_music_open_returns_to_songs_and_allows_the_next_song() -> StageResult {
    let mut host = Driver::default();
    let mut stage = stage();
    host.song.music.set_track("MAIN", b"missing\0audio.ogg");
    load_stage(&mut stage, &mut host, false)?;
    assert!(!stage.ready());
    assert!(!host.output().paused());
    let events = host.events.take();
    assert!(events.iter().any(|e| e == "Songs"));
    assert!(!events.iter().any(|e| e == "voices"));
    assert_eq!(events.last().unwrap(), "Song contains broken tracks!");
    leave_stage(&mut stage, &mut host)?;
    host.song.music.stems.clear();
    load_stage(&mut stage, &mut host, false)?;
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
        host.song.music.set_track("MAIN", b"missing\0audio.ogg");
        let desktop = crate::game::desktop();
        let reload = desktop.screen_input(0x300, 21, 0x40, 0xc0, &[]);
        stage_input(&mut stage, &mut host, &reload)?;
        assert!(!stage.ready());
        assert!(!host.output().paused());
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
        host.output().pause(true);
        panic!("gameplay failure");
    })?;
    assert!(!stage.ready());
    assert!(stage.clock.is_empty());
    assert!(!host.output().paused());
    assert!(host.events.take().iter().any(|e| e == "Songs"));
    leave_stage(&mut stage, &mut host)?;
    host.enter(&mut stage)?;
    assert!(stage.ready());
    Ok(())
}
