//! Keep the audio and song state from the end of the instrument pass until
//! the timer has been drawn. The results countdown advances during drawing.
use super::{Stage, StagePass, StageUpdate, advance, select_menu, timer, types::*};
use crate::{settings::Binding, textures::types::Layout};

#[derive(Debug, PartialEq, Eq)]
enum BackgroundLayer {
    Fill,
    Picture,
    Camera,
    Movie,
    Borders,
}

impl Backdrop {
    fn layers(
        &self,
        image: bool,
        camera: bool,
        video: bool,
    ) -> impl Iterator<Item = BackgroundLayer> {
        use BackgroundLayer::*;
        [
            self.fill.then_some(Fill),
            image.then_some(Picture),
            camera.then_some(Camera),
            Some(if video { Movie } else { Borders }),
        ]
        .into_iter()
        .flatten()
    }

    fn fill_quad(&self, height: f32) -> crate::textures::types::Quad {
        let mut area = crate::textures::layout(self.fill_aspect);
        area.fixed_width(1.);
        crate::textures::solid(
            area.left(),
            area.top(height),
            area.right_edge(),
            area.bottom_edge(height),
        )
    }
}

// Retain the handles for one song, never a read guard across a stage pass.
// An instrument or vocal callback can change the next pass's settings.
pub(super) struct FrameSettings {
    video_delay: Binding,
    karaoke: Binding,
    style: Binding,
    lyric_wrap: Binding,
    lyric_shadow: Binding,
    difficulty: Binding,
    pitch: Binding,
    autoplay: Binding,
}

impl Stage {
    fn frame_settings(&self, host: &impl super::Host) -> &FrameSettings {
        self.frame_settings.get_or_init(|| {
            let config = host.settings();
            FrameSettings {
                video_delay: config.setting("audio/video_delay"),
                karaoke: config.setting("game/karaoke_mode"),
                style: config.setting("game/Textstyle"),
                lyric_wrap: config.setting("game/lyric_wrap"),
                lyric_shadow: config.setting("game/lyric_shadow"),
                difficulty: config.setting("game/difficulty"),
                pitch: config.setting("game/pitch"),
                autoplay: config.setting("game/autoplay"),
            }
        })
    }
}

impl FrameSettings {
    fn vocals(&self, time: f64, paused: bool, instruments: bool) -> Result<VocalFrame, String> {
        let karaoke = self.karaoke.get();
        let style = self.style.get();
        let difficulty = self.difficulty.get();
        let pitch = self.pitch.get();
        Ok(VocalFrame {
            scene: VocalScene {
                time,
                paused,
                instruments,
                karaoke: karaoke.count()?.into(),
                progressive: style.count()? != 0,
                lyric_wrap: self.lyric_wrap.get().flag()?,
                lyric_shadow: self.lyric_shadow.get().flag()?,
            },
            difficulty: difficulty.count()?.into(),
            pitch: pitch.flag()?,
        })
    }
}

fn playback(
    stage: &Stage,
    output: &Output,
    settings: &FrameSettings,
    time: f64,
) -> super::StageResult<Playback> {
    Ok(Playback {
        time,
        paused: output.paused(),
        playing: output.playing(),
        results: stage.has_results(),
        menu: stage.menu_open(),
        autoplay: settings.autoplay.get().flag()?,
    })
}

pub(crate) fn stage_event(
    stage: &mut Stage,
    host: &mut impl super::Host,
    event: &Action,
) -> super::StageResult {
    if !stage.ready() {
        return Ok(());
    }
    let output = host.output();
    let state = playback(
        stage,
        output,
        stage.frame_settings(&*host),
        output.position(),
    )?;
    let timeout = host.results_timeout()?;
    super::stage_action(stage, host, state, event, timeout)
}

pub(crate) fn prepare_stage(stage: &mut Stage, host: &mut impl super::Host) -> super::StageResult {
    if !stage.ready() {
        return Ok(());
    }
    let enabled = stage.controller_events(&*host.chart()?, stage.has_results());
    host.router().enable_devices(enabled);
    // Preparation tracks the audio clock even with a nonzero video delay.
    let time = if let Some((time, seek, length)) = host.output().stage_progress() {
        host.queue().progress(time, seek, length);
        time
    } else {
        host.output().position()
    };
    host.update(stage, &StageUpdate::Prepare(time))?;
    stage.prepare_band(time - stage.gap.seconds());
    Ok(())
}

impl Stage {
    pub(crate) fn draw_backdrop(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        choices: &mut Backgrounds,
        time: f64,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::display::{self, types::Layer};
        use BackgroundLayer::*;
        let transform = display::configured_background(painter.settings())?;
        painter.transformed(window, Layer::Model, &transform, |window| {
            self.media.fallback(painter, choices)?;
            let image = self.media.has_picture();
            let video = self.media.has_movie();
            let bg = super::backdrop(image, self.media.picture_aspect(painter), video);
            for layer in bg.layers(image, self.media.has_camera(), video) {
                match layer {
                    Fill => {
                        painter.fill_background(window, &bg.fill_quad(painter.screen_height()))?
                    }
                    Picture if video && !self.media.has_camera() => {
                        // The adjacent movie pass draws the visible part of this picture.
                    }
                    Picture => self.media.draw_picture(painter, window)?,
                    Camera => self.media.webcam(painter, window)?,
                    Movie => self.media.draw_movie(painter, window, time, None)?,
                    Borders => self.borders(painter, window, bg.border(0.))?,
                }
            }
            Ok(())
        })
    }
}

pub(crate) fn render_stage(stage: &mut Stage, host: &mut impl super::Host) -> super::StageResult {
    if !stage.ready() {
        return Ok(());
    }
    let length = host.output().duration();
    let time = host.output().position()
        - f64::from(stage.frame_settings(&*host).video_delay.get().decimal()?);
    host.paint(stage, &StagePass::Backdrop(time))?;
    let chart_time = time - stage.gap.seconds();

    // Instruments can toggle pause. Lyrics see the value before the
    // instrument pass, but the timer and end-of-song logic see it after.
    let paused = host.output().paused();
    super::play_stage(stage, host, chart_time)?;
    if !stage.has_results() {
        host.update_scoring();
        let instruments = !stage.instruments.empty();
        let frame = stage
            .frame_settings(&*host)
            .vocals(chart_time, paused, instruments)?;
        host.paint(stage, &StagePass::Singers(frame))?;
    }
    // The vocal pass can change the stage. Sample it again for the timer.
    let settings = stage.frame_settings(&*host);
    let mut playback = playback(stage, host.output(), settings, time)?;
    playback.autoplay &= host.playing().allows_autoplay();
    let scene = Scene {
        playback,
        length,
        karaoke: settings.karaoke.get().count()? != 0,
        instruments: !stage.instruments.empty(),
        singers: !stage.singers.empty(),
        microphones: host.has_microphones(),
    };
    let hud = stage.hud(&*host.chart()?, scene);
    if !hud.scene.playback.results {
        host.paint(stage, &StagePass::Timer(&hud))?;
    }
    finish_stage(stage, host, &hud)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Playlist,
    Advance,
    Fade,
    Draw,
    Grade,
}

/// The score window appears one frame after grading. A screen transition
/// skips all overlays, including the automatic selection of vocal parts.
pub(crate) fn finish_stage(
    stage: &mut Stage,
    host: &mut impl super::Host,
    hud: &Hud,
) -> super::StageResult {
    let empty = hud.scene.playback.results && host.empty_results(stage);
    let outcome = stage.finish_frame(hud, empty);
    match outcome {
        Outcome::Continue => {}
        Outcome::Playlist => {
            host.activate(host.after_song());
            return Ok(());
        }
        Outcome::Advance => return advance(host),
        Outcome::Fade | Outcome::Draw => {
            if outcome == Outcome::Fade {
                host.output().fade_out(crate::playback::MIX_RATE.into(), 1.);
            }
            host.paint(stage, &StagePass::Results)?;
        }
        Outcome::Grade => {
            let seconds = host.results_timeout()?;
            stage.arm_results(seconds);
            host.update(stage, &StageUpdate::Grade)?;
        }
    }

    host.paint(stage, &StagePass::InstrumentMenus)?;
    if stage.menu_open() {
        host.paint(stage, &StagePass::Menu)?;
        // The voice selector stays closed after starting the song. Its
        // old Start row must not fire again when the countdown expires.
        if stage.start_default() {
            select_menu(stage, host, false)?;
        }
    }
    host.paint(stage, &StagePass::Title)
}

pub(crate) fn place_hud(progress: &mut Layout, timer: &mut Layout, song: &mut Layout) {
    progress.fixed_width(0.4).left_at(-0.5).screen_top(0.);
    timer.screen_top(0.5 * progress.height);
    song.screen_bottom(-0.01);
}

impl Stage {
    pub(crate) fn hud(&self, chart: &Chart, scene: Scene) -> Hud {
        let playback = scene.playback;
        Hud {
            phase: self.phase(playback.time, playback.menu),
            timer: timer(playback.time, scene.length),
            controllers: chart.has_controllers(),
            scene,
        }
    }

    pub(crate) fn set_prompts(&mut self, prompts: Prompts) {
        self.prompts = prompts;
    }

    #[cfg(test)]
    fn song_label(&self) -> &[u8] {
        self.song_info.as_bytes()
    }

    #[cfg(test)]
    fn timer_label(&self) -> &[u8] {
        self.clock.as_bytes()
    }

    pub(crate) fn prepare_labels(&mut self, chart: &Chart, hud: &Hud) {
        let scene = hud.scene;
        chart
            .timeline
            .write_clock(hud.timer.seconds, self.gap.seconds(), &mut self.clock);
        let prompt = if scene.singers && !scene.instruments && !scene.playback.results {
            self.prompt(
                hud.phase,
                scene.karaoke,
                scene.playback.autoplay,
                scene.microphones,
            )
        } else {
            Prompt::None
        };
        self.clock.push_str(match prompt {
            Prompt::Skip => &self.prompts.skip,
            Prompt::Autoplay => &self.prompts.autoplay,
            Prompt::Grading => &self.prompts.grading,
            Prompt::Prepare => &self.prompts.prepare,
            Prompt::Choose => &self.prompts.choose,
            _ => "",
        });
        self.song_info.clear();
        self.song_info.push_str(&chart.info.artist);
        self.song_info.push_str(" - ");
        self.song_info.push_str(&chart.info.title);
    }

    fn finish_frame(&mut self, hud: &Hud, empty: bool) -> Outcome {
        let scene = hud.scene;
        let grading = Grading {
            karaoke: scene.karaoke,
            controllers: hud.controllers,
            has_tracks: hud.controllers,
            length: scene.length,
            empty,
            timeout: scene.playback.results && self.results_expired(),
        };
        self.outcome(scene.playback, grading, hud.phase)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{animation::WALL, library::empty_chart};

    #[test]
    fn theme_borders_are_only_drawn_without_a_movie() {
        use BackgroundLayer::*;
        let backdrop = crate::sing::backdrop(true, 2.4, true);
        assert_eq!(
            backdrop.layers(true, true, true).collect::<Vec<_>>(),
            [Fill, Picture, Camera, Movie]
        );
        assert_eq!(
            backdrop.layers(true, false, true).collect::<Vec<_>>(),
            [Fill, Picture, Movie]
        );
        assert_eq!(
            backdrop.layers(true, false, false).collect::<Vec<_>>(),
            [Fill, Picture, Borders]
        );
        let empty = crate::sing::backdrop(false, 0., false);
        assert_eq!(
            empty.layers(false, true, false).collect::<Vec<_>>(),
            [Camera, Borders]
        );
    }

    #[test]
    fn widescreen_fill_extends_past_the_letterbox_and_centers_on_screen() {
        let backdrop = crate::sing::backdrop(true, 2.4, false);
        let fill = backdrop.fill_quad(0.5625);
        let height = 0.5f32 / 1.33;
        let points = fill.vertices.map(|v| (v.position[0], v.position[1]));
        assert_eq!(
            points,
            [
                (-0.5, -height),
                (0.5, -height),
                (-0.5, height),
                (0.5, height)
            ]
        );
    }

    #[test]
    fn only_a_visible_singer_prompt_advances_the_autoplay_cycle() {
        WALL.set(0);
        let chart = empty_chart(0);
        let mut stage = Stage::default();
        stage.set_notes(vec![]);
        let mut scene = Scene {
            playback: Playback {
                playing: true,
                autoplay: true,
                time: 65.9,
                ..Default::default()
            },
            length: 68.,
            ..Default::default()
        };
        WALL.set(10_000_000_000);
        stage.prepare_labels(&chart, &stage.hud(&chart, scene));
        assert_eq!(stage.timer_label(), b"01:05");
        scene.singers = true;
        scene.instruments = true;
        stage.prepare_labels(&chart, &stage.hud(&chart, scene));
        assert_eq!(stage.timer_label(), b"01:05");
        scene.instruments = false;
        scene.playback.results = true;
        stage.prepare_labels(&chart, &stage.hud(&chart, scene));
        assert_eq!(stage.timer_label(), b"01:05");
        scene.playback.results = false;
        let hud = stage.hud(&chart, scene);
        stage.set_prompts(Prompts {
            prepare: "   Prepare!".into(),
            autoplay: "   Auto".into(),
            ..Default::default()
        });
        stage.prepare_labels(&chart, &hud);
        assert_eq!(stage.timer_label(), b"01:05   Prepare!");
        assert_eq!(stage.finish_frame(&hud, false), Outcome::Grade);
        stage.prepare_labels(&chart, &stage.hud(&chart, scene));
        assert_eq!(stage.timer_label(), b"01:05   Auto");
    }

    #[test]
    fn hud_uses_the_bar_height_and_updates_labels_after_reload() {
        use crate::textures::{layout, types::Anchor};
        let mut stage = Stage::default();
        let mut chart = empty_chart(0);
        chart.info.artist = "Björk".into();
        chart.info.title = "星".into();
        stage.prepare_labels(&chart, &stage.hud(&chart, Scene::default()));
        assert_eq!(stage.song_label(), "Björk - 星".as_bytes());
        let storage = stage.song_label().as_ptr();
        chart.info.title.clear();
        stage.prepare_labels(&chart, &stage.hud(&chart, Scene::default()));
        assert_eq!(stage.song_label(), "Björk - ".as_bytes());
        assert_eq!(stage.song_label().as_ptr(), storage);
        let mut progress = layout(2.);
        let mut timer = layout(3.);
        let mut song = layout(4.);
        place_hud(&mut progress, &mut timer, &mut song);
        assert_eq!(
            (progress.x, progress.y, progress.width, progress.height),
            (-0.5, 0., 0.4, 0.2)
        );
        assert_eq!(
            (progress.screen, progress.horizontal),
            (Anchor::Start, Anchor::Start)
        );
        assert_eq!((timer.screen, timer.y), (Anchor::Start, 0.1));
        assert_eq!((song.screen, song.y), (Anchor::End, -0.01));
    }

    #[test]
    fn results_timeout_can_expire_during_the_timer_draw() {
        WALL.set(0);
        let chart = empty_chart(0);
        let mut stage = Stage::default();
        stage.arm_results(1);
        let scene = Scene {
            playback: Playback {
                playing: true,
                results: true,
                ..Default::default()
            },
            length: f64::NAN,
            ..Default::default()
        };
        let hud = stage.hud(&chart, scene);
        assert!(!hud.timer.ready);
        assert_eq!(stage.finish_frame(&hud, false), Outcome::Draw);
        WALL.set(1_000_000_000);
        assert_eq!(stage.finish_frame(&hud, false), Outcome::Fade);
        assert_eq!(stage.finish_frame(&hud, false), Outcome::Draw);
    }
}
