//! Desktop resources stay alive through the active screen's last exit.
//! Start the library once the graphics driver has created the window.
//! The SDL window outlives the session, including the last image ticket.

use super::{BannerArt, Banners, Desktop, banners, desktop, events::Batch};
use crate::graph::AssetResult;
use crate::menu::{Performance, types::PanelHost};
use crate::{browser, devices, input, playlist};

// Drop screens before the mixer, then close the library and artwork
// worker while the SDL system still owns the original GL context.
pub(crate) struct Live {
    pub(super) banners: Box<Banners>,
    art: Box<BannerArt>,
    pub(super) runtime: Box<Desktop>,
    performance: Performance,
    #[cfg(feature = "webserver")]
    service: crate::http::Service,
    tagger: Option<crate::playback::Tagger>,
    pub(super) queue: std::sync::Arc<playlist::Queue>,
    library: Box<browser::Library>,
    pub(super) system: Box<crate::sdl::System>,
    version: &'static str,
    discovery: &'static crate::devices::types::Discovery,
}

impl Live {
    pub(super) fn input_batch(&mut self) -> Batch<'_> {
        Batch {
            events: &mut self.system.events,
            controllers: &mut self.performance.controllers,
            settings: self.system.painter.settings(),
            desktop: &self.runtime,
        }
    }

    pub(super) fn panel(&mut self) -> PanelHost<'_> {
        PanelHost {
            performance: &mut self.performance,
            library: &mut self.library,
            queue: &self.queue,
            banners: &self.banners,
            desktop: &self.runtime,
            version: self.version,
            discovery: self.discovery,
            system: &self.system,
            art: &mut self.art,
        }
    }

    pub(super) fn update_tagging(&mut self, reloaded: bool) {
        if let Some(tagger) = &mut self.tagger {
            let selected = if self.runtime.active.get() == Some(super::ScreenId::Songs) {
                self.library.view.selection().cloned()
            } else {
                None
            };
            tagger.update(self.library.loader.progress(), selected, reloaded);
        }
    }

    pub(super) fn ready(&mut self) -> crate::library::Progress {
        self.tagger = crate::playback::Tagger::start(self.queue.clone());
        self.library.loader.progress().clone()
    }

    #[cfg(feature = "webserver")]
    pub(super) fn update_webserver(&mut self, progress: &crate::library::Progress) {
        self.service.update(progress, &self.library.notice, &self.queue);
    }

    pub(super) fn stop(&mut self) {
        #[cfg(feature = "webserver")]
        self.service.stop();
    }
}

pub(crate) fn open_game(
    directory: &[u8],
    title: &str,
    version: &'static str,
    probe: crate::cli::types::AudioProbe<'static>,
) -> AssetResult<Box<Live>> {
    let mut system = crate::sdl::initialize()?;
    let discovery = probe.devices;
    let config = probe.settings();
    // Opening the sample decoders is independent of graphics. Finish before
    // entering the intro so the first notification can play immediately.
    let audio = devices::Session::default();
    let output = audio.output();
    std::thread::scope(|scope| -> AssetResult<()> {
        std::thread::Builder::new()
            .name("Theme audio".into())
            .spawn_scoped(scope, || output.load_theme_effects(config, None))?;
        // Fontconfig can build its database while SDL creates the GL
        // context. Select Pango's thread-local map on the display thread.
        let fonts = std::thread::Builder::new()
            .name("Theme fonts".into())
            .spawn_scoped(scope, || {
                crate::graph::register_fonts(config).map_err(|e| e.to_string())
            })?;
        system.start(title)?;
        fonts.join().map_err(|_| "Font registration failed")??;
        crate::graph::select_font_map();
        Ok(())
    })?;
    // Avoid competing with the graphics driver for CPU and disk bandwidth.
    let library = browser::open_library(directory)?;
    let audio = audio.open(discovery, config)?;
    let controllers = input::controllers(config)?;
    let playing = playlist::NowPlaying::default();
    let runtime = desktop();
    let queue = std::sync::Arc::new(playlist::Queue::cached(&crate::assets::locations().cache));
    let art = Box::new(BannerArt::load(system.painter, None)?);
    let banners = banners();
    crate::logging::record(
        crate::logging::types::System::Audio,
        crate::logging::types::Level::Notice,
        b"Starting the audio subsystem (errors printed on console may be ignored).",
    );
    Ok(Box::new(Live {
        banners,
        art,
        runtime,
        performance: Performance {
            results: Default::default(),
            playing,
            controllers,
            audio,
        },
        #[cfg(feature = "webserver")]
        service: crate::http::Service::new(config),
        tagger: None,
        queue,
        library,
        system,
        version,
        discovery,
    }))
}
