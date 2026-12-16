//! Desktop resources stay alive through the active screen's last exit.
//! The library starts scanning before graphics and audio initialization.
//! The SDL window outlives the session, including the last image ticket.

use super::{banners, desktop};
use crate::{browser, devices, input, playlist};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "desktop")]
mod ffi {
    extern "C++" {
        include!("performous-core/src/cli.rs.h");
        #[namespace = "cli"]
        type AudioProbe<'a> = crate::cli::ffi::AudioProbe<'a>;
        include!("performous-core/src/browser.rs.h");
        #[namespace = "browser"]
        type Library = crate::browser::ffi::Library;
        #[namespace = "input"]
        type ControllerHost = crate::input::ffi::ControllerHost;
        #[namespace = "input"]
        type ControllerState = crate::input::ControllerState;
        #[namespace = "devices"]
        type Session = crate::devices::Session;
        include!("performous-core/src/game.rs.h");
        type Banners = crate::game::Banners;
        type BannerArt = crate::game::BannerArt;
        type Desktop = crate::game::Desktop;
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        include!("performous-core/src/playlist.rs.h");
        #[namespace = "playlist"]
        type Queue = crate::playlist::Queue;
        #[namespace = "playlist"]
        type NowPlaying = crate::playlist::NowPlaying;
        include!("performous-core/src/sdl.rs.h");
        #[namespace = "desktop_sdl"]
        type System = crate::sdl::System;
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "shaders"]
        type Handles = crate::shader::ffi::Handles;
    }

    struct WindowSetup<'a> {
        system: &'a mut System,
        surface: &'a Surface,
        handles: &'a mut Handles,
        title: &'a str,
    }

    // Rust drops fields in declaration order. The selected song, controllers
    // and audio streams must remain available until all views are gone.
    struct GameSession {
        banners: Box<Banners>,
        art: Box<BannerArt>,
        queue: Box<Queue>,
        runtime: Box<Desktop>,
        playing: Box<NowPlaying>,
        controllers: Box<ControllerState>,
        audio: Box<Session>,
        // Stop the scanner, save the database and drain artwork last.
        library: Box<Library>,
    }

    extern "Rust" {
        fn open_session(
            probe: AudioProbe,
            window: WindowSetup,
            directory: &[u8],
            ports: UniquePtr<ControllerHost>,
            painter: &Painter,
        ) -> Result<Box<GameSession>>;
    }
}

fn open_session(
    probe: ffi::AudioProbe<'_>,
    window: ffi::WindowSetup<'_>,
    directory: &[u8],
    ports: cxx::UniquePtr<ffi::ControllerHost>,
    painter: &ffi::Painter,
) -> crate::graph::AssetResult<Box<ffi::GameSession>> {
    let text = crate::library::ffi::chart_locale()?.locale();
    let library = browser::open_library(text, directory)?;
    crate::graph::load_fonts(probe.config)?;
    window
        .system
        .start(window.surface, window.title, window.handles)?;
    let audio = devices::open_audio(probe.devices, probe.labels, probe.config)?;
    let controllers = input::controllers(text.codecs(), probe.config, ports)?;
    let playing = playlist::now_playing();
    let runtime = desktop();
    let queue = playlist::new_queue();
    let art = super::banners::banner_art(painter)?;
    let banners = banners();
    crate::logging::record(
        crate::logging::ffi::System::AUDIO,
        crate::logging::ffi::Level::Notice,
        b"Starting the audio subsystem (errors printed on console may be ignored).",
    );
    Ok(Box::new(ffi::GameSession {
        banners,
        art,
        queue,
        runtime,
        playing,
        controllers,
        audio,
        library,
    }))
}
