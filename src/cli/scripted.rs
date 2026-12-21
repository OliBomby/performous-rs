//! Embedded hosts and launch fixtures provide their own resources.
//! They never construct a platform console or touch live SDL devices.
use super::{
    ffi::*,
    joystick,
    launch::{self, Driver, Host, Startup},
};
use crate::{game::Running, graph::AssetResult};
use cxx::UniquePtr;
use std::pin::Pin;

struct Scripted<'a> {
    app: Pin<&'a mut Application>,
    platform: UniquePtr<Resource>,
    logger: UniquePtr<Resource>,
}

impl Driver for UniquePtr<AudioDriver> {
    fn initialize(&self) -> i32 {
        AudioDriver::initialize(self)
    }
    fn error_text(&self, code: i32) -> &str {
        AudioDriver::error_text(self, code)
    }
    fn terminate(&self) {
        AudioDriver::terminate(self);
    }
}

impl Host for Scripted<'_> {
    type Audio = UniquePtr<AudioDriver>;

    fn print(&mut self, error: bool, bytes: &[u8]) {
        self.app.as_mut().print(error, bytes);
    }
    fn audio_driver(&mut self) -> Self::Audio {
        self.app.as_mut().audio_driver()
    }
    fn start_log(&mut self, console: Level, _: &str, _: &str) -> AssetResult<()> {
        self.app.as_mut().scripted_paths()?;
        self.logger = self.app.as_mut().start_logging(console);
        self.platform = self.app.as_mut().scripted_platform();
        Ok(())
    }
    fn features(&self) -> Features {
        self.app.features()
    }
    fn configure(&mut self) -> AssetResult<()> {
        Ok(self.app.as_mut().configure_embedded()?)
    }
    fn settings(&self) -> &Registry {
        self.app.settings()
    }
    fn audio_probe(&mut self) -> AssetResult<AudioProbe<'_>> {
        Ok(self.app.as_mut().audio_probe())
    }
    fn joystick(&mut self, _title: &str) -> AssetResult<()> {
        if let Some(mut window) = self.app.as_mut().joystick_test()?.as_mut() {
            window.as_mut().scripted_start()?;
            return joystick::poll(self, &mut window);
        }
        #[cfg(feature = "desktop-sdl")]
        return joystick::live(self, _title);
        #[cfg(not(feature = "desktop-sdl"))]
        Ok(())
    }
    fn load_catalog(&mut self) -> AssetResult<()> {
        let mut catalog = self.app.as_mut().scripted_catalog()?;
        let locale = crate::assets::narrow_bytes(&crate::assets::locations().locale.bytes)?;
        crate::settings::open_catalog(
            catalog.as_mut().ok_or("Missing scripted catalog")?,
            &mut self.settings().setting("game/language").edit(),
            false,
            &[],
            &locale,
        )
    }
    fn open_game(&mut self, directory: &[u8], _title: &str) -> AssetResult<Running> {
        Ok(Running::Scripted(
            self.app.as_mut().scripted_game(directory),
        ))
    }
}

pub(super) fn launch(
    app: Pin<&mut Application>,
    args: Vec<Argument>,
    package: &str,
    version: &str,
) -> AssetResult<bool> {
    let host = Scripted {
        app,
        platform: UniquePtr::null(),
        logger: UniquePtr::null(),
    };
    launch::run(&mut Startup::new(host), args, package, version)
}
