//! Desktop resources stay alive through the active screen's last exit.
//! The library starts scanning before graphics and audio initialization.
//! The SDL window outlives the session, including the last image ticket.

use super::{
    BannerArt, Banners, Desktop, banners, desktop,
    ffi::{Feedback, InputBatch, Layer},
    frames::Frame,
};
use crate::graph::AssetResult;
use crate::menu::{Performance, ffi::PanelHost};
use crate::{browser, devices, input, playlist};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "desktop")]
mod ffi {
    extern "C++" {
        include!("performous-core/src/cli.rs.h");
        include!("performous-core/src/browser.rs.h");
        #[namespace = "browser"]
        type Library = crate::browser::ffi::Library;
        include!("performous-core/src/menu.rs.h");
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
        include!("performous-core/src/library.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        include!("performous-core/src/playlist.rs.h");
        #[namespace = "playlist"]
        type Queue = crate::playlist::Queue;
        include!("performous-core/src/sdl.rs.h");
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "shaders"]
        type Driver = crate::shader::ffi::Driver;
        #[namespace = "cli"]
        type Application = crate::cli::ffi::Application;
        type LiveHost = crate::menu::ffi::LiveHost;
    }

    struct GameSetup {
        driver: UniquePtr<Driver>,
        surface: &'static Surface,
        title: &'static str,
        painter: &'static Painter,
        labels: &'static Labels,
        version: &'static str,
    }

    // SAFETY: the surface, painter, labels, version and title are static.
    // The host owns the library and queue through the final screen
    // callback. The browser lock protects shared chart access.
    unsafe extern "C++" {
        fn game_setup(self: &Application) -> Result<GameSetup>;
        fn attach_game(
            self: &Application,
            queue: Box<Queue>,
            library: Box<Library>,
        ) -> UniquePtr<LiveHost>;
        fn ready(self: Pin<&mut LiveHost>);
        fn stop(self: Pin<&mut LiveHost>);
    }
}

// Drop screens before the mixer, then close the library and artwork
// worker while the SDL system still owns the original GL context.
pub(crate) struct Live {
    banners: Box<Banners>,
    art: Box<BannerArt>,
    runtime: Box<Desktop>,
    performance: Performance,
    native: cxx::UniquePtr<ffi::LiveHost>,
    system: Box<crate::sdl::System>,
    painter: &'static ffi::Painter,
    labels: &'static ffi::Labels,
    version: &'static str,
    locale: &'static crate::library::ffi::ChartText,
    discovery: &'static crate::devices::ffi::Discovery,
}

impl Live {
    fn panels(&mut self) -> PanelHost<'_> {
        let shared = self.native.pin_mut().shared_panel();
        PanelHost {
            services: shared.services,
            painter: self.painter,
            performance: &mut self.performance,
            locale: self.locale,
            store: shared.store,
            songs: shared.songs,
            loader: shared.loader,
            queue: shared.queue,
            banners: &self.banners,
            labels: self.labels,
            desktop: &self.runtime,
            version: self.version,
            discovery: self.discovery,
            system: &self.system,
            art: &self.art,
            backgrounds: shared.backgrounds,
        }
    }
}

impl Frame for Live {
    fn views(&self) -> &Desktop {
        &self.runtime
    }
    fn runtime(&mut self) -> &mut Desktop {
        &mut self.runtime
    }
    fn feedback(&mut self) -> Feedback<'_> {
        Feedback {
            banners: &self.banners,
            #[cfg(feature = "native-tests")]
            settings: crate::settings::desktop_settings(),
            labels: self.labels,
        }
    }
    fn input_batch(&mut self) -> InputBatch<'_> {
        InputBatch {
            events: &mut self.system.events,
            performance: &mut self.performance,
            #[cfg(feature = "native-tests")]
            settings: crate::settings::desktop_settings(),
            desktop: &self.runtime,
        }
    }
    fn panel(&mut self) -> Option<PanelHost<'_>> {
        Some(self.panels())
    }
    fn update_screen(&mut self) -> AssetResult<()> {
        if self.runtime.pending.get().is_none() {
            return Ok(());
        }
        self.panels().update_screen()
    }
    fn render(&mut self, layer: Layer) -> AssetResult<()> {
        self.panels().render(layer)
    }
    fn screenshot(&mut self) -> AssetResult<()> {
        self.system.screenshot()
    }
    fn resize(&mut self) -> AssetResult<()> {
        self.system.apply_mode()
    }
    fn swap(&mut self) {
        self.system.swap();
    }
    fn sync_gpu(&mut self) {
        self.system.surface.sync_gpu();
    }
    fn ready(&mut self) -> crate::library::Progress {
        // Borrow the loader before any other consumer can use the browser.
        // The loop uses only the independent progress handle after startup.
        let progress = self
            .native
            .pin_mut()
            .shared_panel()
            .loader
            .progress()
            .clone();
        self.native.pin_mut().ready();
        progress
    }
    fn stop(&mut self) {
        self.native.pin_mut().stop();
    }
}

pub(crate) fn diagnostic_window(
    app: &ffi::Application,
) -> crate::graph::AssetResult<Box<crate::sdl::System>> {
    let setup = app.game_setup()?;
    let mut system = crate::sdl::initialize(setup.driver, setup.surface)?;
    system.start(setup.title)?;
    Ok(system)
}

pub(crate) fn open_game(app: &ffi::Application, directory: &[u8]) -> AssetResult<Box<Live>> {
    let setup = app.game_setup()?;
    let mut system = crate::sdl::initialize(setup.driver, setup.surface)?;
    let discovery = setup.labels.audio_apis()?;
    let locale = crate::library::ffi::chart_locale()?;
    let text = locale.locale();
    let library = browser::open_library(text, directory)?;
    let config = crate::settings::desktop_settings();
    crate::graph::load_fonts(config)?;
    system.start(setup.title)?;
    let audio = devices::open_audio(discovery, setup.labels, config)?;
    let controllers = input::controllers(text.codecs(), config)?;
    let playing = playlist::NowPlaying::default();
    let runtime = desktop();
    let queue = playlist::new_queue();
    let art = super::banners::banner_art(setup.painter)?;
    let banners = banners();
    crate::logging::record(
        crate::logging::ffi::System::AUDIO,
        crate::logging::ffi::Level::Notice,
        b"Starting the audio subsystem (errors printed on console may be ignored).",
    );
    Ok(Box::new(Live {
        banners,
        art,
        runtime,
        performance: Performance {
            playing,
            controllers,
            audio,
        },
        native: app.attach_game(queue, library),
        system,
        painter: setup.painter,
        labels: setup.labels,
        version: setup.version,
        locale,
        discovery,
    }))
}
