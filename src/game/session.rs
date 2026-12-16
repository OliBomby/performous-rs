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
        include!("graphic/window.hh");
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
        include!("performous-core/src/library.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        include!("performous-core/src/sdl.rs.h");
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "shaders"]
        type Driver = crate::shader::ffi::Driver;
    }

    struct GameSetup {
        driver: &'static Driver,
        surface: &'static Surface,
        title: &'static str,
        painter: &'static Painter,
        labels: &'static Labels,
        version: &'static str,
    }

    // SAFETY: the driver, surface, painter, labels and build strings are static.
    unsafe extern "C++" {
        fn game_setup() -> Result<GameSetup>;
    }
}

// Drop screens before the mixer, then close the library and artwork
// worker while the SDL system still owns the original GL context.
pub(crate) struct Live {
    banners: Box<Banners>,
    art: Box<BannerArt>,
    runtime: Box<Desktop>,
    performance: Performance,
    #[cfg(feature = "webserver")]
    service: Option<crate::http::Service>,
    queue: std::sync::Arc<playlist::Queue>,
    library: Box<browser::Library>,
    system: Box<crate::sdl::System>,
    labels: &'static ffi::Labels,
    version: &'static str,
    locale: &'static crate::library::ffi::ChartText,
    discovery: &'static crate::devices::ffi::Discovery,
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
    fn panel<T>(
        &mut self,
        action: impl FnOnce(&mut PanelHost<'_>) -> AssetResult<T>,
    ) -> AssetResult<Option<T>> {
        let mut catalog = self
            .library
            .catalog
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let catalog = &mut *catalog;
        action(&mut PanelHost {
            #[cfg(feature = "webserver")]
            notice: &catalog.notice,
            painter: self.system.painter,
            performance: &mut self.performance,
            locale: self.locale,
            store: &mut catalog.history,
            songs: &mut catalog.view,
            loader: &self.library.loader,
            queue: &self.queue,
            banners: &self.banners,
            labels: self.labels,
            desktop: &self.runtime,
            version: self.version,
            discovery: self.discovery,
            system: &self.system,
            art: &self.art,
            backgrounds: &mut self.library.backgrounds,
        })
        .map(Some)
    }
    fn update_screen(&mut self) -> AssetResult<()> {
        if self.runtime.pending.get().is_none() {
            return Ok(());
        }
        self.with_panel(|panel| panel.update_screen())
    }
    fn render(&mut self, layer: Layer) -> AssetResult<()> {
        self.with_panel(|panel| panel.render(layer))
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
        let progress = self.library.loader.progress().clone();
        #[cfg(feature = "webserver")]
        {
            self.service = crate::http::Service::start(
                progress.clone(),
                self.library.catalog.clone(),
                self.queue.clone(),
            );
        }
        progress
    }
    fn stop(&mut self) {
        #[cfg(feature = "webserver")]
        drop(self.service.take());
    }
}

pub(crate) fn diagnostic_window() -> crate::graph::AssetResult<Box<crate::sdl::System>> {
    let setup = ffi::game_setup()?;
    let mut system = crate::sdl::initialize(setup.driver, setup.surface, setup.painter)?;
    system.start(setup.title)?;
    Ok(system)
}

pub(crate) fn open_game(directory: &[u8]) -> AssetResult<Box<Live>> {
    let setup = ffi::game_setup()?;
    let mut system = crate::sdl::initialize(setup.driver, setup.surface, setup.painter)?;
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
    let queue = std::sync::Arc::new(playlist::Queue::default());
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
        #[cfg(feature = "webserver")]
        service: None,
        queue,
        library,
        system,
        labels: setup.labels,
        version: setup.version,
        locale,
        discovery,
    }))
}
