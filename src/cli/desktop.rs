//! Construct the platform host before collecting command-line arguments.
//! The Windows console must exist when the application redirects stderr.
use super::{
    launch::{Startup, run},
    native_argument,
};
use std::process::ExitCode;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "cli")]
mod ffi {
    #[derive(Default)]
    struct Build {
        package: String,
        version: String,
        shared: String,
        locale: String,
    }

    // SAFETY: constructed once on the SDL main thread. The application
    // outlives all startup resources and every callback from launch.
    unsafe extern "C++" {
        include!("application.hh");
        type Application = crate::cli::ffi::Application;
        fn start_desktop(build: &mut Build) -> UniquePtr<Application>;
    }
}

pub fn desktop() -> ExitCode {
    let mut build = ffi::Build::default();
    let mut app = ffi::start_desktop(&mut build);
    let args = std::env::args_os().skip(1).map(native_argument).collect();
    let mut startup = Startup::desktop(build.shared, build.locale);
    match run(
        &mut startup,
        app.pin_mut(),
        args,
        &build.package,
        &build.version,
    ) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            // Keep the logger and console alive for the startup diagnostic.
            #[cfg(feature = "desktop-sdl")]
            crate::sdl::report_fatal(error.to_string().as_bytes());
            #[cfg(not(feature = "desktop-sdl"))]
            eprintln!("FATAL ERROR: {error}");
            std::process::abort()
        }
    }
}
