//! Desktop resources stay alive through the active screen's last exit.
//! The SDL window and song library are opened before this session and
//! outlive all of its native handles.

use super::{banners, desktop};
use crate::{devices, input, playlist};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "desktop")]
mod ffi {
    extern "C++" {
        include!("performous-core/src/cli.rs.h");
        #[namespace = "cli"]
        type AudioProbe<'a> = crate::cli::ffi::AudioProbe<'a>;
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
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
    }

    extern "Rust" {
        fn open_session(
            probe: AudioProbe,
            codecs: &Codecs,
            ports: UniquePtr<ControllerHost>,
            painter: &Painter,
        ) -> Result<Box<GameSession>>;
    }
}

fn open_session(
    probe: ffi::AudioProbe<'_>,
    codecs: &ffi::Codecs,
    ports: cxx::UniquePtr<ffi::ControllerHost>,
    painter: &ffi::Painter,
) -> crate::graph::AssetResult<Box<ffi::GameSession>> {
    let audio = devices::open_audio(probe.devices, probe.labels, probe.config)?;
    let controllers = input::controllers(codecs, probe.config, ports)?;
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
    }))
}
