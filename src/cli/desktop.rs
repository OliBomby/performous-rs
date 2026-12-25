//! Construct the platform host before collecting command-line arguments.
//! The Windows console must exist when the application redirects stderr.
use super::{launch::run, native_argument, types::AudioProbe};
use crate::{game::Running, graph::AssetResult, logging};
use std::process::ExitCode;

pub(super) fn desktop_probe() -> AudioProbe<'static> {
    AudioProbe {
        devices: &crate::devices::types::Discovery,
        labels: &crate::settings::types::Labels,
    }
}

/// Installation layout and drivers selected for this executable.
pub struct DesktopBuild {
    pub package: &'static str,
    pub version: &'static str,
    pub shared: &'static str,
    pub locale: &'static str,
    pub midi: bool,
    pub webcam: bool,
}

#[cfg(target_os = "macos")]
fn configure_bundle() -> Result<(), &'static str> {
    use crate::platform::{apple, desktop_bundle};
    let resources = apple::bundle_resources().unwrap_or_default();
    let environment = desktop_bundle(&resources, || apple::preferred_language().unwrap_or_default())?;
    environment.apply(|key, value| {
        // The bundle provides UTF-8 paths, and all keys are ASCII literals.
        let _ = pangocairo::glib::setenv(key.to_str().expect("bundle key"), value, true);
    });
    Ok(())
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

impl PortAudio {
    fn open() -> Result<Self, String> {
        let code = Pa_Initialize();
        if code != 0 {
            let error = Pa_GetErrorText(code).to_str().expect("PortAudio error text is ASCII");
            return Err(format!("Pa_Initialize failed: {error} ({code})\n"));
        }
        Ok(Self)
    }
}

impl Drop for PortAudio {
    fn drop(&mut self) {
        Pa_Terminate();
    }
}

// Drop screens and streams before the logger, and terminate PortAudio last.
// On startup failure retain them until the error has been reported.
#[derive(Default)]
pub(super) struct Desktop {
    pub(super) game: Option<Running>,
    logger: Option<logging::DesktopLog>,
    audio: Option<PortAudio>,
}

impl Desktop {
    pub(super) fn print(&mut self, error: bool, bytes: &[u8]) {
        // On Windows the GUI process may only have the CRT streams
        // attached by the console guard. Preserve their text translation.
        #[cfg(windows)]
        logging::console_write(error, bytes);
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
    pub(super) fn initialize(&mut self, level: &[u8], build: &DesktopBuild, version: &str) -> AssetResult<bool> {
        let upper = crate::encoding::map_case(level, crate::encoding::types::Mapping::Upper)?;
        let console = logging::level(&upper);
        match PortAudio::open() {
            Ok(audio) => self.audio = Some(audio),
            Err(message) => {
                self.print(true, message.as_bytes());
                return Ok(false);
            }
        }
        #[cfg(windows)]
        let roaming = String::from_utf16(&crate::platform::windows::roaming_folder()?)?;
        #[cfg(not(windows))]
        let roaming = "";
        crate::assets::bootstrap(build.shared, build.locale, roaming.as_bytes())?;
        self.logger = Some(logging::start_desktop(build.package, version, console)?);
        #[cfg(target_os = "macos")]
        configure_bundle()?;
        Ok(true)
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
    std::panic::set_hook(Box::new(|info| {
        if !super::IN_TASK.try_with(|active| active.get()).unwrap_or(false) {
            abort_with(|| super::panic_message(info.payload()))
        }
    }));
    SDL_SetMainReady();
    #[cfg(windows)]
    let _console = {
        crate::platform::windows::initialize_crt();
        logging::connect_console(crate::platform::windows::attach_parent());
        Console
    };
    let args = std::env::args_os().skip(1).map(native_argument).collect();
    let mut app = Desktop::default();
    match run(&mut app, args, &build) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        // Keep the logger and console alive for the startup diagnostic.
        Err(error) => abort_with(|| error.to_string().into_bytes()),
    }
}
