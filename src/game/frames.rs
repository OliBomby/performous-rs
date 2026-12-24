//! Frame ordering and pacing. Screens can request a transition during
//! drawing or input. Only the next frame applies it.
use super::{ScreenId, View, session::Live, types::Layer};
use crate::animation::steady_ticks;
use crate::graph::AssetResult;
use crate::library::Progress;
use crate::profiler::Profile;

pub(crate) type Running = Box<Live>;

fn loading(host: &mut Live, key: &str, progress: f32) -> AssetResult<()> {
    let message = host.labels.translate(key.as_bytes());
    host.banners
        .load_message(std::str::from_utf8(&message)?, progress);
    host.panel().render(Layer::Loading)?;
    Ok(())
}

fn begin_frame(
    host: &mut Live,
    progress: &Progress,
    fps: &crate::settings::Binding,
) -> AssetResult<bool> {
    let benchmark = fps.get().flag()?;
    let reloaded = progress.take_notice();
    if reloaded {
        host.queue.restore(progress.songs());
    }
    host.update_tagging(reloaded);
    if reloaded {
        let panel = host.panel();
        let text = panel.labels.count_message(
            "Done Loading!\n Loaded {0} songs.",
            progress.songs().count(),
        )?;
        panel.banners.open_dialog(panel.painter, text.as_bytes())?;
    }
    // A screenshot belongs to the previous frame, even when a navigation
    // request and the capture key arrived in the same event batch.
    if host.runtime.take_screenshot() {
        let saved = host.system.screenshot();
        if let Err(error) = &saved {
            use crate::logging::{
                record,
                types::{Level, System},
            };
            record(
                System::Image,
                Level::Error,
                format!("Screenshot failed, exception={error}").as_bytes(),
            );
        }
        let key = if saved.is_ok() {
            "Screenshot taken!"
        } else {
            "Screenshot failed!"
        };
        host.banners.notice(&host.labels.translate(key.as_bytes()));
    }
    host.panel().update_screen()?;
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

impl FrameOp {
    fn perform(self, host: &mut Live) -> AssetResult<()> {
        match self {
            Self::Draw => host.panel().render(Layer::Screen)?,
            Self::Swap => host.system.swap(),
            Self::Sync => host.system.surface.sync_gpu(),
            Self::Upload => crate::textures::upload_frame()?,
            Self::Prepare => host.panel().prepare()?,
            Self::ShowFps(fps) => host.banners.notice_text(&format!("{fps} FPS")),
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
        let mut complete = true;
        for (op, label) in [
            (FrameOp::Draw, "draw"),
            (FrameOp::Swap, "swap"),
            (FrameOp::Prepare, "textures"),
        ] {
            // Upload without the browser lock, but charge both steps
            // to the original textures checkpoint.
            if (op == FrameOp::Prepare && !perform(FrameOp::Upload))
                || !perform(op)
                || (benchmark && !perform(FrameOp::Sync))
            {
                complete = false;
                break;
            }
            if benchmark {
                profile.checkpoint(label, ticks());
            }
        }
        // A persistent rendering error must not prevent input or quit events.
        let benchmark = benchmark && complete;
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

impl Live {
    /// The launcher holds the session across every callback and the final save.
    pub(crate) fn run(&mut self, camera_enabled: bool) -> AssetResult<()> {
        use crate::logging::{
            self,
            types::{Level, System},
        };
        self.runtime.camera_enabled = camera_enabled;
        loading(self, "Loading audio samples...", 0.5)?;
        let settings = self.system.painter.settings();
        self.panel()
            .performance
            .audio
            .load_theme_effects(settings, None);
        loading(self, "Creating screens...", 0.7)?;
        for screen in ScreenId::ALL {
            let view = View::new(screen);
            self.runtime.screens[screen as usize] = Some(view.into());
        }
        self.runtime.activate(ScreenId::Intro);
        loading(self, "Entering main menu...", 0.8)?;
        self.panel().update_screen()?;
        loading(self, "Loading complete!", 1.)?;
        let progress = self.ready();
        let start = steady_ticks();
        logging::record(
            System::Logger,
            Level::Info,
            b"Assets loaded, entering main loop.",
        );
        run_frames(self, start, &progress)?;
        {
            // Keep the scanner out until registry changes and any device restart
            // have finished.
            let _saving = progress.lock_browser();
            self.panel().save_config(false)?;
        }
        // Release the browser lock before joining the list consumer. The final
        // screen can still use the live scanner, audio devices and GL context.
        self.stop();
        self.panel().close_screen()?;
        self.queue.discard_cache();
        Ok(())
    }
}

fn report_error(host: &Live, error: &dyn std::error::Error) {
    use crate::logging::{
        record,
        types::{Level, System},
    };
    record(
        System::Logger,
        Level::Error,
        format!("Caught error, exception={error}").as_bytes(),
    );
    host.banners.notice_text(&format!("ERROR: {error}"));
}

fn run_frames(host: &mut Live, start: i64, progress: &Progress) -> AssetResult<()> {
    let mut timer = Timer::new(start);
    let mut profile = Profile::default();
    let fps = host.system.painter.settings().setting("graphic/fps");
    while !host.runtime.finished() {
        #[cfg(feature = "webserver")]
        host.update_webserver(progress);
        profile.begin_frame(steady_ticks());
        let mut drawing = Some(progress.lock_browser());
        let benchmark = match begin_frame(host, progress, &fps) {
            Ok(benchmark) => benchmark,
            Err(error) => {
                report_error(host, &*error);
                // Failed exits leave the old screen active. A failed entry
                // needs a usable destination before the next draw.
                if host.runtime.active.get().is_none() {
                    host.runtime.activate(ScreenId::Intro);
                    host.panel().update_screen()?;
                }
                false
            }
        };
        timer.draw(benchmark, &mut profile, steady_ticks, |op| {
            if matches!(op, FrameOp::Swap | FrameOp::WaitUntil(_) | FrameOp::Events) {
                drawing.take();
            }
            let _access =
                matches!(op, FrameOp::Prepare | FrameOp::Events).then(|| progress.lock_browser());
            if let Err(error) = op.perform(host) {
                report_error(host, &*error);
                return false;
            }
            true
        });
        // Release the browser before writing profiler output, including
        // after a failed draw, texture update, wait or event.
        drop(drawing);
        if benchmark {
            use crate::logging::{
                record_message,
                types::{Level, System},
            };
            record_message(System::Profiler, Level::Debug, profile.report("mainloop"));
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
    fn a_failed_frame_still_waits_and_pumps_input() {
        let ops = [
            FrameOp::Draw,
            FrameOp::Swap,
            FrameOp::Upload,
            FrameOp::Prepare,
        ];
        for failure in ops {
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
            let mut expected = ops[..=ops.iter().position(|op| *op == failure).unwrap()].to_vec();
            expected.extend([FrameOp::WaitUntil(10_000_072), FrameOp::Events]);
            assert_eq!(calls, expected);
            assert_eq!(timer.start, 900);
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
                FrameOp::WaitUntil(10_000_000),
                FrameOp::Events,
                FrameOp::Draw,
                FrameOp::Sync,
                FrameOp::Swap,
                FrameOp::Sync,
                FrameOp::Upload,
                FrameOp::Prepare,
                FrameOp::Sync,
                FrameOp::Events,
            ]
        );
    }

    #[test]
    fn the_screen_registry_uses_native_names_in_construction_order() {
        for (index, screen) in ScreenId::ALL.into_iter().enumerate() {
            assert_eq!(screen as usize, index);
            assert_eq!(ScreenId::named(screen.name()), Ok(screen));
        }
        assert!(ScreenId::named("Unknown").is_err());
        assert_eq!(
            ScreenId::ALL.map(ScreenId::name),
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
