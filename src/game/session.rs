//! Desktop resources stay alive through the active screen's last exit.
//! The library starts scanning before graphics and audio initialization.
//! The SDL window outlives the session, including the last image ticket.

use super::{BannerArt, Banners, Desktop, banners, desktop, events::Batch};
use crate::graph::AssetResult;
use crate::library::types::Text;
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
    pub(super) labels: &'static crate::settings::types::Labels,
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
            painter: self.system.painter,
            performance: &mut self.performance,
            library: &mut self.library,
            locale: &Text,
            queue: &self.queue,
            banners: &self.banners,
            labels: self.labels,
            desktop: &self.runtime,
            version: self.version,
            discovery: self.discovery,
            system: &self.system,
            art: &self.art,
        }
    }

    pub(super) fn update_tagging(&mut self, reloaded: bool) {
        if let Some(tagger) = &mut self.tagger {
            let selected = if self.runtime.active.get() == Some(super::ScreenId::Songs) {
                self.library.view.selected()
            } else {
                crate::library::Song::default()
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
        self.service
            .update(progress, &self.library.notice, &self.queue);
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
    let labels = probe.labels;
    let library = browser::open_library(&Text, directory)?;
    let config = probe.settings();
    crate::graph::load_fonts(config)?;
    system.start(title)?;
    let audio = devices::open_audio(discovery, config)?;
    let controllers = input::controllers(config)?;
    let playing = playlist::NowPlaying::default();
    let runtime = desktop();
    let queue = std::sync::Arc::new(
        crate::library::native_path(&crate::assets::locations().cache.bytes)
            .map(playlist::Queue::cached)
            .unwrap_or_default(),
    );
    let art = super::banners::banner_art(system.painter)?;
    let banners = banners();
    crate::logging::record(
        crate::logging::types::System::AUDIO,
        crate::logging::types::Level::Notice,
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
        service: crate::http::Service::new(config),
        tagger: None,
        queue,
        library,
        system,
        labels,
        version,
        discovery,
    }))
}
