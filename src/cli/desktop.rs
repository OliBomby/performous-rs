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

    enum ExceptionKind {
        Missing,
        Standard,
        Foreign,
    }

    struct NativeException {
        kind: ExceptionKind,
        message: Vec<u8>,
    }

    extern "Rust" {
        fn terminate_native();
        #[cfg(feature = "native-tests")]
        fn exception_message() -> Vec<u8>;
    }

    // SAFETY: Returns a copy of the exception being handled on the
    // calling thread. No pointers to the exception cross the bridge.
    unsafe extern "C++" {
        include!("application.hh");
        fn active_exception() -> NativeException;
    }

    // SAFETY: constructed once on the SDL main thread. The application
    // outlives all startup resources and every callback from launch.
    unsafe extern "C++" {
        type Application = crate::cli::ffi::Application;
        fn start_desktop(build: &mut Build) -> UniquePtr<Application>;
        #[cfg(windows)]
        fn roaming_folder() -> Result<String>;
        #[cfg(target_os = "macos")]
        #[namespace = "platform"]
        type Bundle = crate::platform::ffi::Bundle;
        #[cfg(target_os = "macos")]
        fn bundle_resources() -> String;
        #[cfg(target_os = "macos")]
        fn preferred_language() -> String;
        #[cfg(target_os = "macos")]
        fn apply_bundle(environment: &mut Bundle);
    }
}

#[cfg(windows)]
pub(super) use ffi::roaming_folder;

#[cfg(target_os = "macos")]
pub(super) fn configure_bundle() -> Result<(), &'static str> {
    let mut environment =
        crate::platform::desktop_bundle(&ffi::bundle_resources(), ffi::preferred_language)?;
    ffi::apply_bundle(&mut environment);
    Ok(())
}

fn exception_message() -> Vec<u8> {
    let exception = ffi::active_exception();
    match exception.kind {
        ffi::ExceptionKind::Missing => {
            b"std::terminate() was called without an active exception.".to_vec()
        }
        ffi::ExceptionKind::Standard => exception.message,
        _ => b"Unknown exception (not derived from std::exception).".to_vec(),
    }
}

fn terminate_native() {
    abort_with(exception_message);
}

fn abort_with(message: impl FnOnce() -> Vec<u8>) -> ! {
    use std::{cell::Cell, sync::Mutex};

    // Never wait on our own dialog if describing the exception fails.
    // Other failing threads wait here until the first aborts the process.
    thread_local! { static REPORTING: Cell<bool> = const { Cell::new(false) }; }
    static DIALOG: Mutex<()> = Mutex::new(());
    if REPORTING.replace(true) {
        std::process::abort();
    }
    let _guard = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "desktop-sdl")]
    crate::sdl::report_fatal(&message());
    #[cfg(not(feature = "desktop-sdl"))]
    eprintln!("FATAL ERROR: {}", String::from_utf8_lossy(&message()));
    std::process::abort()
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
        // Keep the logger and console alive for the startup diagnostic.
        Err(error) => abort_with(|| error.to_string().into_bytes()),
    }
}
