//! Construct the platform host before collecting command-line arguments.
//! The Windows console must exist when the application redirects stderr.
use super::{
    ffi::{AudioProbe, Features},
    launch::{Driver, Host, Startup, run},
    native_argument,
};
use crate::{
    encoding::ffi::Codecs,
    game::Running,
    graph::AssetResult,
    logging::{self, ffi::Level},
    settings::Registry,
};
use std::process::ExitCode;

fn desktop_probe() -> AssetResult<AudioProbe<'static>> {
    let labels = crate::settings::ffi::config_labels()?;
    Ok(AudioProbe {
        devices: labels.audio_apis()?,
        labels,
        #[cfg(feature = "native-tests")]
        config: crate::settings::desktop_settings(),
    })
}

/// Installation layout and drivers selected for this executable by CMake.
pub struct DesktopBuild {
    pub package: &'static str,
    pub version: &'static str,
    pub shared: &'static str,
    pub locale: &'static str,
    pub midi: bool,
    pub webcam: bool,
}

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "cli")]
mod ffi {
    // SAFETY: Called on the SDL main thread. The descriptors, codecs and
    // PortAudio messages are static. Console output is consumed synchronously.
    unsafe extern "C++" {
        include!("application.hh");
        include!("performous-core/src/encoding.rs.h");
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
        fn install_terminate();
        #[cfg(windows)]
        fn initialize_crt();
        #[cfg(windows)]
        fn connect_console(attached: bool);
        fn desktop_codecs() -> &'static Codecs;
        #[cfg(windows)]
        fn console_write(error: bool, bytes: &[u8]);
        #[cfg(target_os = "macos")]
        fn bundle_resources() -> String;
        #[cfg(target_os = "macos")]
        fn preferred_language() -> String;
        #[cfg(target_os = "macos")]
        fn set_bundle_value(key: &[u8], value: String);
    }
}

#[cfg(target_os = "macos")]
fn configure_bundle() -> Result<(), &'static str> {
    let environment =
        crate::platform::desktop_bundle(&ffi::bundle_resources(), ffi::preferred_language)?;
    environment.apply(|key, value| ffi::set_bundle_value(key.to_bytes_with_nul(), value));
    Ok(())
}

pub(super) fn abort_with(message: impl FnOnce() -> Vec<u8>) -> ! {
    use std::{cell::Cell, sync::Mutex};

    // Never wait on our own dialog if describing the exception fails.
    // Other failing threads wait here until the first aborts the process.
    thread_local! { static REPORTING: Cell<bool> = const { Cell::new(false) }; }
    static DIALOG: Mutex<()> = Mutex::new(());
    if REPORTING.replace(true) {
        std::process::abort();
    }
    let _guard = DIALOG.lock().unwrap_or_else(|e| e.into_inner());
    crate::sdl::report_fatal(&message());
    std::process::abort()
}

// SAFETY: the desktop launch guard balances every successful initialization
// with termination after the last stream closes. PortAudio owns static
// error messages independently of device and library lifetimes.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn Pa_Initialize() -> i32;
    safe fn Pa_GetErrorText(code: i32) -> abistr::CStrPtr<'static>;
    safe fn Pa_Terminate() -> i32;
}

struct PortAudio;

impl Driver for PortAudio {
    fn initialize(&self) -> i32 {
        Pa_Initialize()
    }
    fn error_text(&self, code: i32) -> &str {
        Pa_GetErrorText(code)
            .to_str()
            .expect("PortAudio error text is ASCII")
    }
    fn terminate(&self) {
        Pa_Terminate();
    }
}

struct Desktop<'a> {
    build: &'a DesktopBuild,
    logger: Option<logging::DesktopLog>,
}

impl Host for Desktop<'_> {
    type Audio = PortAudio;

    fn print(&mut self, error: bool, bytes: &[u8]) {
        // On Windows the GUI process may only have the CRT streams
        // attached by the console guard. Preserve their text translation.
        #[cfg(windows)]
        ffi::console_write(error, bytes);
        #[cfg(not(windows))]
        {
            use std::io::{self, Write};
            let write = |out: &mut dyn Write| {
                let _ = out.write_all(bytes);
                let _ = out.flush();
            };
            if error {
                write(&mut io::stderr().lock());
            } else {
                write(&mut io::stdout().lock());
            }
        }
    }
    fn codecs(&self) -> &Codecs {
        ffi::desktop_codecs()
    }
    fn audio_driver(&mut self) -> Self::Audio {
        PortAudio
    }
    fn start_log(&mut self, console: Level, package: &str, version: &str) -> AssetResult<()> {
        #[cfg(windows)]
        let roaming = String::from_utf16(&crate::platform::windows::roaming_folder()?)?;
        #[cfg(not(windows))]
        let roaming = "";
        crate::assets::bootstrap(self.build.shared, self.build.locale, roaming.as_bytes())?;
        self.logger = Some(logging::start_desktop(package, version, console)?);
        #[cfg(target_os = "macos")]
        configure_bundle()?;
        Ok(())
    }
    fn features(&self) -> Features {
        Features {
            midi: self.build.midi,
            webcam: self.build.webcam,
            server: cfg!(feature = "webserver"),
        }
    }
    fn configure(&mut self) -> AssetResult<()> {
        crate::settings::load_desktop(self.codecs())?;
        Ok(())
    }
    fn settings(&self) -> &Registry {
        crate::settings::desktop_settings()
    }
    fn audio_probe(&mut self) -> AssetResult<AudioProbe<'_>> {
        desktop_probe()
    }
    fn joystick(&mut self, title: &str) -> AssetResult<()> {
        super::joystick::live(self, title)
    }
    fn open_game(&mut self, directory: &[u8], title: &str) -> AssetResult<Running> {
        crate::game::open_game(directory, title, self.build.version, desktop_probe()?)
            .map(Running::Live)
    }
}

// SAFETY: SDL_SetMainReady has no arguments or result. Call it once
// from the desktop entry, before any SDL initialization or worker.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn SDL_SetMainReady();
}

#[cfg(windows)]
struct Console;

#[cfg(windows)]
impl Drop for Console {
    fn drop(&mut self) {
        crate::platform::windows::detach();
    }
}

pub fn desktop(build: DesktopBuild) -> ExitCode {
    ffi::install_terminate();
    SDL_SetMainReady();
    #[cfg(windows)]
    let _console = {
        ffi::initialize_crt();
        ffi::connect_console(crate::platform::windows::attach_parent());
        Console
    };
    crate::platform::random::seed();
    let args = std::env::args_os().skip(1).map(native_argument).collect();
    let mut startup = Startup::new(Desktop {
        build: &build,
        logger: None,
    });
    match run(&mut startup, args, build.package, build.version) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        // Keep the logger and console alive for the startup diagnostic.
        Err(error) => abort_with(|| error.to_string().into_bytes()),
    }
}
