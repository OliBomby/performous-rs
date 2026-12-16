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
        include!("performous-core/src/browser.rs.h");
        #[namespace = "browser"]
        type Library = crate::browser::ffi::Library;
        include!("performous-core/src/menu.rs.h");
        #[namespace = "menus"]
        type Performance = crate::menu::Performance;
        include!("performous-core/src/game.rs.h");
        type Banners = crate::game::Banners;
        type BannerArt = crate::game::BannerArt;
        type Desktop = crate::game::Desktop;
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        include!("performous-core/src/playlist.rs.h");
        #[namespace = "playlist"]
        type Queue = crate::playlist::Queue;
        include!("performous-core/src/sdl.rs.h");
        #[namespace = "desktop_sdl"]
        type System = crate::sdl::System;
        #[namespace = "display"]
        type Surface = crate::display::ffi::Surface;
        #[namespace = "shaders"]
        type Driver = crate::shader::ffi::Driver;
        #[namespace = "cli"]
        type Application = crate::cli::ffi::Application;
        type FrameHost = crate::game::ffi::FrameHost;
    }

    // Rust drops fields in declaration order. The selected song, controllers
    // and audio streams must remain available until all views are gone.
    struct GameSession {
        banners: Box<Banners>,
        art: Box<BannerArt>,
        queue: Box<Queue>,
        runtime: Box<Desktop>,
        performance: Box<Performance>,
        // Stop the scanner, save the database and drain artwork last.
        library: Box<Library>,
    }

    // Keep the GL context and event pump alive while the game drops
    // screens, stops the mixer and drains the library's artwork queue.
    struct DesktopSession {
        game: GameSession,
        system: Box<System>,
        painter: &'static Painter,
    }

    struct GameSetup {
        driver: UniquePtr<Driver>,
        surface: &'static Surface,
        title: &'static str,
        painter: &'static Painter,
    }

    // SAFETY: the surface and painter are stateless function-local
    // statics and the title is a string literal. The host keeps the
    // session on the main thread through the final screen callback.
    unsafe extern "C++" {
        fn game_setup(self: &Application) -> Result<GameSetup>;
        fn attach_game(self: &Application, session: Box<DesktopSession>) -> UniquePtr<FrameHost>;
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

pub(crate) fn open_game(
    mut app: std::pin::Pin<&mut ffi::Application>,
    directory: &[u8],
) -> crate::graph::AssetResult<cxx::UniquePtr<ffi::FrameHost>> {
    let setup = app.game_setup()?;
    let mut system = crate::sdl::initialize(setup.driver, setup.surface)?;
    let probe = app.as_mut().audio_probe();
    let text = crate::library::ffi::chart_locale()?.locale();
    let library = browser::open_library(text, directory)?;
    let config = probe.settings();
    crate::graph::load_fonts(config)?;
    system.start(setup.title)?;
    let audio = devices::open_audio(probe.devices, probe.labels, config)?;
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
    let game = ffi::GameSession {
        banners,
        art,
        queue,
        runtime,
        performance: Box::new(crate::menu::Performance {
            playing,
            controllers,
            audio,
        }),
        library,
    };
    Ok(app.attach_game(Box::new(ffi::DesktopSession {
        game,
        system,
        painter: setup.painter,
    })))
}
