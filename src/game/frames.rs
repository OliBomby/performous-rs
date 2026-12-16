//! Own the frame clock and ordering without borrowing the live Desktop.
//! Screen callbacks can change that Desktop, even during a draw or an event.
use super::{
    View,
    ffi::{FrameHost, Layer},
};
use crate::animation::steady_ticks;
use crate::library::Progress;
use crate::menu::{PanelKind, ffi::PanelHost, panel_screen};
use crate::profiler::Profile;
use std::pin::Pin;

#[derive(Clone, Copy)]
enum Screen {
    Panel(PanelKind),
    Stage,
}

const SCREENS: [(Screen, &str); 8] = [
    (Screen::Panel(PanelKind::Intro), "Intro"),
    (Screen::Panel(PanelKind::Songs), "Songs"),
    (Screen::Stage, "Sing"),
    (Screen::Panel(PanelKind::Practice), "Practice"),
    (Screen::Panel(PanelKind::AudioDevices), "AudioDevices"),
    (Screen::Panel(PanelKind::Paths), "Paths"),
    (Screen::Panel(PanelKind::Players), "Players"),
    (Screen::Panel(PanelKind::Playlist), "Playlist"),
];

fn loading(
    mut host: Pin<&mut FrameHost>,
    key: &str,
    progress: f32,
) -> crate::graph::AssetResult<()> {
    let ui = host.as_mut().feedback();
    let message = ui.labels.translate(key.as_bytes())?;
    ui.banners
        .load_message(std::str::from_utf8(&message)?, progress);
    host.render(Layer::Loading)?;
    Ok(())
}

fn begin_frame(
    mut host: Pin<&mut FrameHost>,
    progress: &Progress,
    fps: &crate::settings::Binding,
) -> crate::graph::AssetResult<bool> {
    #[cfg(feature = "native-tests")]
    host.as_mut().begin_frame();
    let benchmark = fps.get().flag().expect("graphic/fps");
    if progress.take_notice() {
        let panel = host.as_mut().panel().ok_or("Missing desktop panels")?;
        let text = panel.labels().count_message(
            "Done Loading!\n Loaded {0} songs.",
            progress.songs().count(),
        )?;
        panel
            .banners()
            .open_dialog(panel.painter(), text.as_bytes())?;
    }
    // A screenshot belongs to the previous frame, even when a navigation
    // request and the capture key arrived in the same event batch.
    if host.views().take_screenshot() {
        let saved = host.as_mut().screenshot();
        if let Err(error) = &saved {
            use crate::logging::{
                ffi::{Level, System},
                record,
            };
            record(
                System::IMAGE,
                Level::Error,
                format!("Screenshot failed, exception={error}").as_bytes(),
            );
        }
        let key = if saved.is_ok() {
            "Screenshot taken!"
        } else {
            "Screenshot failed!"
        };
        let ui = host.as_mut().feedback();
        ui.banners.notice(&ui.labels.translate(key.as_bytes())?);
    }
    host.as_mut().update_screen()?;
    Ok(benchmark)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FrameOp {
    Draw,
    Sync,
    Swap,
    Upload,
    Prepare,
    ShowFps(u32),
    WaitUntil(i64),
    Events,
}

fn wait_until(deadline: i64, now: i64, sleep: impl FnOnce(std::time::Duration)) {
    if deadline > now {
        sleep(std::time::Duration::from_nanos(deadline.abs_diff(now)));
    }
}

// Retail frames borrow the SDL system just for the operation. The
// native launch fixture supplies its own swap and resize callbacks.
#[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
impl FrameHost {
    fn screenshot(self: Pin<&mut Self>) -> crate::graph::AssetResult<()> {
        self.window_system().screenshot()
    }

    fn swap(self: Pin<&mut Self>) {
        self.window_system().swap();
    }

    pub(super) fn resize(self: Pin<&mut Self>) -> crate::graph::AssetResult<()> {
        self.window_system().apply_mode()
    }
}

impl FrameHost {
    fn panel(self: Pin<&mut Self>) -> Option<PanelHost<'_>> {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        if !self.has_panels() {
            return None;
        }
        Some(self.panels())
    }

    pub(super) fn with_panel(
        self: Pin<&mut Self>,
        action: impl FnOnce(&mut PanelHost<'_>) -> crate::graph::AssetResult<()>,
    ) -> crate::graph::AssetResult<()> {
        if let Some(mut panel) = self.panel() {
            action(&mut panel)?;
        }
        Ok(())
    }

    fn update_screen(self: Pin<&mut Self>) -> crate::graph::AssetResult<()> {
        if self.views().pending.get().is_none() {
            return Ok(());
        }
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        if !self.has_panels() {
            return self.views().update_screen();
        }
        self.panels().update_screen()
    }

    fn render(mut self: Pin<&mut Self>, layer: Layer) -> crate::graph::AssetResult<()> {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        if self.as_mut().scripted_draw(layer)? {
            return Ok(());
        }
        #[cfg(feature = "desktop-sdl")]
        return self.as_mut().panels().render(layer);
        #[cfg(not(feature = "desktop-sdl"))]
        Err("Missing scripted draw".into())
    }
}

impl FrameOp {
    fn perform(self, host: Pin<&mut FrameHost>) -> Result<(), Box<dyn std::error::Error>> {
        match self {
            Self::Draw => host.render(Layer::Screen)?,
            Self::Swap => host.swap(),
            Self::Sync => host.sync_gpu(),
            Self::Upload => crate::textures::upload_frame()?,
            Self::Prepare => host.with_panel(|panel| panel.prepare())?,
            Self::ShowFps(fps) => host.feedback().banners.notice_text(&format!("{fps} FPS")),
            Self::WaitUntil(deadline) => wait_until(deadline, steady_ticks(), std::thread::sleep),
            Self::Events => super::events::pump(host, steady_ticks())?,
        }
        Ok(())
    }
}

struct Timer {
    start: i64,
    count: u32,
}

impl Timer {
    fn new(start: i64) -> Self {
        Self { start, count: 0 }
    }

    fn fps(&mut self, now: i64) -> u32 {
        self.count = self.count.saturating_add(1);
        if now.saturating_sub(self.start) <= 1_000_000_000 {
            return 0;
        }
        self.start = self.start.saturating_add(1_000_000_000);
        std::mem::take(&mut self.count)
    }

    fn draw(
        &mut self,
        benchmark: bool,
        profile: &mut Profile,
        mut ticks: impl FnMut() -> i64,
        mut perform: impl FnMut(FrameOp) -> bool,
    ) {
        if benchmark {
            profile.checkpoint("misc", ticks());
        }
        for (op, label) in [
            (FrameOp::Draw, "draw"),
            (FrameOp::Swap, "swap"),
            (FrameOp::Prepare, "textures"),
        ] {
            // Upload without the browser lock, but charge both steps
            // to the original textures checkpoint.
            if op == FrameOp::Prepare && !perform(FrameOp::Upload) {
                return;
            }
            if !perform(op) {
                return;
            }
            if benchmark {
                if !perform(FrameOp::Sync) {
                    return;
                }
                profile.checkpoint(label, ticks());
            }
        }
        if benchmark {
            let fps = self.fps(ticks());
            if fps != 0 && !perform(FrameOp::ShowFps(fps)) {
                return;
            }
            profile.checkpoint("fpsctrl", ticks());
        } else {
            if !perform(FrameOp::WaitUntil(self.start.saturating_add(10_000_000))) {
                return;
            }
            *self = Self::new(ticks());
        }
        if perform(FrameOp::Events) && benchmark {
            profile.checkpoint("events", ticks());
        }
    }
}

/// The launcher holds the session across every callback and the final save.
pub(crate) fn run(
    mut host: Pin<&mut FrameHost>,
    camera_enabled: bool,
) -> crate::graph::AssetResult<()> {
    use crate::logging::{
        self,
        ffi::{Level, System},
    };
    host.as_mut().runtime().camera_enabled = camera_enabled;
    loading(host.as_mut(), "Loading audio samples...", 0.5)?;
    host.as_mut().with_panel(|panel| {
        let settings = panel.painter().settings();
        panel.audio_mut().load_theme_effects(settings)?;
        Ok(())
    })?;
    loading(host.as_mut(), "Creating screens...", 0.7)?;
    for (kind, name) in SCREENS {
        let view = host
            .as_mut()
            .panel()
            .map(|panel| match kind {
                Screen::Stage => Ok(View::Stage(crate::sing::stage())),
                Screen::Panel(kind) => panel_screen(kind, panel.painter).map(View::Panel),
            })
            .transpose()?;
        host.as_mut()
            .runtime()
            .register_screen(name.to_owned(), view);
    }
    host.views()
        .activate("Intro")
        .expect("registered intro screen");
    loading(host.as_mut(), "Entering main menu...", 0.8)?;
    host.as_mut().update_screen()?;
    loading(host.as_mut(), "Loading complete!", 1.)?;
    host.as_mut().ready();
    let start = steady_ticks();
    logging::record(
        System::LOGGER,
        Level::Info,
        b"Assets loaded, entering main loop.",
    );
    // Take one independent handle so native callbacks can borrow the
    // desktop mutably without aliasing the progress object inside it.
    let progress = host.library_progress().clone();
    run_frames(host.as_mut(), start, &progress)?;
    {
        // Keep the scanner out until registry changes and any device restart
        // have finished. Headless launch probes do not create a panel host.
        let _saving = progress.lock_browser();
        host.as_mut().with_panel(|panel| panel.save_config(false))?;
    }
    // Release the browser lock before joining the list consumer. The final
    // screen can still use the live scanner, audio devices and GL context.
    host.as_mut().stop();
    host.with_panel(|panel| panel.close_screen())
}

fn run_frames(
    mut host: Pin<&mut FrameHost>,
    start: i64,
    progress: &Progress,
) -> crate::graph::AssetResult<()> {
    let mut timer = Timer::new(start);
    let mut profile = Profile::default();
    let fps = host.as_mut().feedback().settings().setting("graphic/fps");
    while !host.views().finished() {
        profile.begin_frame(steady_ticks());
        let mut drawing = Some(progress.lock_browser());
        let benchmark = begin_frame(host.as_mut(), progress, &fps)?;
        timer.draw(benchmark, &mut profile, steady_ticks, |op| {
            if op == FrameOp::Swap {
                drawing.take();
            }
            let _access =
                matches!(op, FrameOp::Prepare | FrameOp::Events).then(|| progress.lock_browser());
            if let Err(error) = op.perform(host.as_mut()) {
                use crate::logging::{
                    ffi::{Level, System},
                    record,
                };
                record(
                    System::LOGGER,
                    Level::Error,
                    format!("Caught error, exception={error}").as_bytes(),
                );
                host.as_mut()
                    .feedback()
                    .banners
                    .notice_text(&format!("ERROR: {error}"));
                return false;
            }
            true
        });
        // Release the browser before writing profiler output, including
        // after a failed draw, texture update, wait or event.
        drop(drawing);
        if benchmark {
            use crate::logging::{
                ffi::{Level, System},
                record_message,
            };
            record_message(System::PROFILER, Level::Debug, profile.report("mainloop"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_only_for_the_remaining_frame_time() {
        let mut sleeps = vec![];
        for now in [9_999_950, 10_000_000, 10_000_001] {
            wait_until(10_000_000, now, |delay| sleeps.push(delay.as_nanos()));
        }
        assert_eq!(sleeps, [50]);
    }

    #[test]
    fn normal_frames_wait_before_processing_events_and_reset_the_counter() {
        let mut timer = Timer::new(15);
        let mut calls = Vec::new();
        let mut profile = Profile::default();
        for now in [10_000_100, 20_000_200] {
            timer.draw(
                false,
                &mut profile,
                || now,
                |op| {
                    calls.push(op);
                    true
                },
            );
        }
        assert_eq!(
            calls,
            [
                FrameOp::Draw,
                FrameOp::Swap,
                FrameOp::Upload,
                FrameOp::Prepare,
                FrameOp::WaitUntil(10_000_015),
                FrameOp::Events,
                FrameOp::Draw,
                FrameOp::Swap,
                FrameOp::Upload,
                FrameOp::Prepare,
                FrameOp::WaitUntil(20_000_100),
                FrameOp::Events,
            ]
        );
        assert!(profile.checkpoint_count() == 0);
        assert_eq!(timer.fps(1_020_000_200), 0);
        assert_eq!(timer.fps(1_020_000_201), 2);
        assert_eq!(timer.fps(2_020_000_201), 1);
    }

    #[test]
    fn upload_or_prepare_failure_skips_wait_and_input_without_advancing_the_deadline() {
        let ops = [
            FrameOp::Draw,
            FrameOp::Swap,
            FrameOp::Upload,
            FrameOp::Prepare,
        ];
        for failure in [FrameOp::Upload, FrameOp::Prepare] {
            let mut timer = Timer::new(72);
            let mut calls = Vec::new();
            timer.draw(
                false,
                &mut Profile::default(),
                || 900,
                |op| {
                    calls.push(op);
                    op != failure
                },
            );
            assert_eq!(
                calls,
                &ops[..=ops.iter().position(|op| *op == failure).unwrap()]
            );
            assert_eq!(timer.start, 72);
        }
    }

    #[test]
    fn benchmark_and_runtime_errors_keep_only_completed_checkpoints() {
        let mut timer = Timer::new(0);
        let mut profile = Profile::default();
        let mut calls = Vec::new();
        for fail in [true, false] {
            timer.draw(
                true,
                &mut profile,
                || 1_000_000_001,
                |op| {
                    calls.push(op);
                    !(fail && op == FrameOp::Swap)
                },
            );
            let expected = if fail { 2 } else { 6 };
            assert_eq!(profile.checkpoint_count(), expected);
            profile.report("mainloop");
        }
        assert_eq!(
            calls,
            [
                FrameOp::Draw,
                FrameOp::Sync,
                FrameOp::Swap,
                FrameOp::Draw,
                FrameOp::Sync,
                FrameOp::Swap,
                FrameOp::Sync,
                FrameOp::Upload,
                FrameOp::Prepare,
                FrameOp::Sync,
                FrameOp::ShowFps(1),
                FrameOp::Events,
            ]
        );
    }

    #[test]
    fn the_screen_registry_uses_native_names_in_construction_order() {
        let mut desktop = crate::game::desktop();
        for (index, (_, name)) in SCREENS.into_iter().enumerate() {
            assert!(desktop.register_screen(name.to_owned(), None));
            assert_eq!(desktop.find(name).unwrap(), index);
        }
        assert_eq!(
            SCREENS.map(|(_, name)| name),
            [
                "Intro",
                "Songs",
                "Sing",
                "Practice",
                "AudioDevices",
                "Paths",
                "Players",
                "Playlist"
            ]
        );
    }
}
