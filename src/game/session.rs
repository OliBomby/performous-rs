//! Desktop resources stay alive through the active screen's last exit.
//! The library starts scanning before graphics and audio initialization.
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
    service: Option<crate::http::Service>,
    tagger: Option<crate::playback::Tagger>,
    queue: std::sync::Arc<playlist::Queue>,
    library: Box<browser::Library>,
    pub(super) system: Box<crate::sdl::System>,
    pub(super) labels: &'static crate::settings::types::Labels,
    version: &'static str,
    locale: &'static crate::library::types::ChartText,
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
            locale: self.locale,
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
        let progress = self.library.loader.progress().clone();
        #[cfg(feature = "webserver")]
        {
            self.service = crate::http::Service::start(
                progress.clone(),
                self.library.notice.clone(),
                self.queue.clone(),
            );
        }
        progress
    }
    pub(super) fn stop(&mut self) {
        #[cfg(feature = "webserver")]
        drop(self.service.take());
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
    let locale = crate::library::types::chart_locale()?;
    let text = locale.locale();
    let library = browser::open_library(text, directory)?;
    let config = probe.settings();
    crate::graph::load_fonts(config)?;
    system.start(title)?;
    let audio = devices::open_audio(discovery, config)?;
    let controllers = input::controllers(config)?;
    let playing = playlist::NowPlaying::default();
    let runtime = desktop();
    let queue = std::sync::Arc::new(playlist::Queue::default());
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
        service: None,
        tagger: None,
        queue,
        library,
        system,
        labels,
        version,
        locale,
        discovery,
    }))
}
