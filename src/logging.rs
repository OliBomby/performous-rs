//! Buffered desktop logs and diagnostics from native libraries.
mod file;
mod redirect;
mod terminal;
mod worker;
pub use file::{LogFile, open_log};
use redirect::{DesktopCapture, StderrPipe};
pub use redirect::{Redirect, redirect};
use std::sync::Mutex;
pub(crate) use worker::record_message;
pub use worker::{active, fatal, finish, level, profile, record, start, stop, writing_file};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ProfileAction {
    Unavailable,
    Start,
    Stop,
}

// Use one ordered list for trace startup and each record's label.
// System names are part of the Performous log format.
macro_rules! log_systems {
    ($($name:ident),+ $(,)?) => {
        #[derive(Debug, Copy, Clone, PartialEq, Eq)]
        #[allow(clippy::upper_case_acronyms)]
        pub enum System { $($name),+ }

        impl System {
            const ALL: &'static [Self] = &[$(Self::$name),+];
            fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name)),+ }
            }
        }
    };
}

log_systems!(
    AUDIO,
    CONFIG,
    CONTROLLERS,
    DANCING,
    DATABASE,
    ENGINE,
    FFMPEG,
    FILESYSTEM,
    I18N,
    IMAGE,
    INSTRUMENTS,
    JSON,
    LOGGER,
    MIDI,
    OPENGL,
    PROFILER,
    SINGING,
    SONGCACHE,
    SONGPARSER,
    SONGS,
    STDERR,
    TEXT,
    WEBCAM,
    WEBSERVER,
);

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "logging")]
mod native {
    #[repr(u8)]
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Level {
        Trace,
        Debug,
        Info,
        Notice,
        Warning,
        Error,
        Off,
    }

    // SAFETY: platform functions operate synchronously on the supplied
    // slices. No buffers or OS handles are retained after returning.
    unsafe extern "C++" {
        include!("logplatform.hh");
        fn local_clock(seconds: i64, text: &mut [u8]);
        #[cfg(windows)]
        fn native_path(name: &[u8]) -> Result<Vec<u8>>;
        #[cfg(all(windows, not(target_env = "gnu")))]
        fn parent_path(path: &[u8]) -> Result<Vec<u8>>;
        #[cfg(windows)]
        fn narrow_path(path: &[u8]) -> Result<Vec<u8>>;
        #[cfg(windows)]
        fn windows_console(error: bool, color: u16, line: &[u8], begin: usize, end: usize);
    }

    // SAFETY: only the process-wide capture owner can call these
    // functions. Installation duplicates the pipe before it returns.
    // Restoration closes that duplicate before Rust joins its reader.
    unsafe extern "C++" {
        fn has_stderr() -> bool;
        fn install_stderr(pipe: &StderrPipe) -> bool;
        fn restore_stderr();
        fn observe_exit();
    }

    extern "Rust" {
        type StderrPipe;
        fn endpoint(self: &StderrPipe) -> usize;
        #[cfg(feature = "native-tests")]
        type DesktopLog;
        #[cfg(feature = "native-tests")]
        fn start_test_log(package: &str, version: &str, level: Level) -> Result<Box<DesktopLog>>;
        fn library_exit() -> bool;
    }
}

pub mod ffi {
    pub use super::System;
    pub use super::native::{Level, local_clock};
    #[cfg(windows)]
    pub use super::native::{narrow_path, native_path, windows_console};
    #[cfg(all(windows, not(target_env = "gnu")))]
    pub use super::native::parent_path;
}

fn banner_time(clock: &[u8; 20]) -> String {
    let text = String::from_utf8_lossy(&clock[..19]);
    text.replace('-', "/").replace(' ', " @ ")
}

// A library can call exit() on a different thread. Keep the capture
// reachable until the launch guard or the exit handler takes it.
static CAPTURE: Mutex<Option<DesktopCapture>> = Mutex::new(None);

pub(crate) struct DesktopLog(());

pub(crate) fn start_desktop(
    package: &str,
    version: &str,
    level: ffi::Level,
) -> std::io::Result<DesktopLog> {
    let mut capture = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if capture.is_some() {
        return Err(std::io::Error::other("Logger already running"));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut clock = [0; 20];
    ffi::local_clock(now.as_secs() as i64, &mut clock);
    let cache = crate::library::path(&crate::assets::locations().cache.bytes)?;
    start(
        cache.join("infolog.txt").as_os_str().as_encoded_bytes(),
        cache.join("profiler.txt").as_os_str().as_encoded_bytes(),
        package,
        version,
        &banner_time(&clock),
        level,
    )?;
    *capture = Some(DesktopCapture::new());
    native::observe_exit();
    Ok(DesktopLog(()))
}

#[cfg(feature = "native-tests")]
fn start_test_log(
    package: &str,
    version: &str,
    level: ffi::Level,
) -> std::io::Result<Box<DesktopLog>> {
    start_desktop(package, version, level).map(Box::new)
}

impl Drop for DesktopLog {
    fn drop(&mut self) {
        end_desktop(false);
    }
}

fn library_exit() -> bool {
    end_desktop(true)
}

fn end_desktop(unexpected: bool) -> bool {
    let mut capture = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(stderr) = capture.take() else {
        return false;
    };
    drop(stderr);
    if unexpected {
        record(
            ffi::System::STDERR,
            ffi::Level::Error,
            b"A library ended Performous, see the messages above.",
        );
    }
    finish();
    true
}

pub(crate) fn toggle_profile(enabled: bool) -> std::io::Result<()> {
    use ffi::{Level, System};
    match profile(enabled) {
        ProfileAction::Start => {
            let paths = crate::assets::locations();
            let name = crate::library::path(&paths.cache.bytes)?.join("profiler.txt");
            let mut message = b"Starting profiler... saving log at=".to_vec();
            message.extend(paths.label(&name.into())?);
            record(System::LOGGER, Level::Notice, &message);
        }
        ProfileAction::Stop => record(System::LOGGER, Level::Notice, b"Stopping profiler..."),
        ProfileAction::Unavailable => {}
    }
    Ok(())
}

#[cfg(test)]
mod desktop_tests {
    #[test]
    fn banner_uses_legacy_date_and_time() {
        assert_eq!(
            super::banner_time(b"2026-02-13 09:08:07\0"),
            "2026/02/13 @ 09:08:07"
        );
    }
}
