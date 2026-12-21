//! Buffered desktop logs and diagnostics from native libraries.
mod file;
mod redirect;
mod terminal;
mod worker;
pub use file::{LogFile, open_log};
use redirect::DesktopCapture;
#[cfg(windows)]
use redirect::StderrPipe;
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
        fn local_fields(seconds: i64, fields: &mut [i32; 6], fallback: &mut [u8]) -> bool;
        #[cfg(all(windows, not(target_env = "gnu")))]
        fn native_path(name: &[u8]) -> Result<Vec<u8>>;
        #[cfg(all(windows, not(target_env = "gnu")))]
        fn parent_path(path: &[u8]) -> Result<Vec<u8>>;
        #[cfg(all(windows, not(target_env = "gnu")))]
        fn narrow_path(path: &[u8]) -> Result<Vec<u8>>;
        #[cfg(windows)]
        fn write_console(
            error: bool,
            color: u16,
            line: &[u8],
            prefix: &[u8],
            label: &[u8],
            body: &[u8],
        );
    }

    // SAFETY: only the process-wide capture owner can call these
    // functions. Installation duplicates the pipe before it returns.
    // Restoration closes that duplicate before Rust joins its reader.
    unsafe extern "C++" {
        #[cfg(windows)]
        fn has_stderr() -> bool;
        #[cfg(windows)]
        fn install_stderr(pipe: &StderrPipe) -> bool;
        #[cfg(windows)]
        fn restore_stderr();
        // Scripted C++ diagnostics borrow the original console until detach.
        #[cfg(all(unix, feature = "native-tests"))]
        fn attach_test_console(saved: i32);
        #[cfg(all(unix, feature = "native-tests"))]
        fn detach_test_console();
    }

    extern "Rust" {
        #[cfg(windows)]
        type StderrPipe;
        #[cfg(windows)]
        fn endpoint(self: &StderrPipe) -> usize;
        #[cfg(feature = "native-tests")]
        type DesktopLog;
        #[cfg(feature = "native-tests")]
        fn start_test_log(package: &str, version: &str, level: Level) -> Result<Box<DesktopLog>>;
    }
}

pub mod ffi {
    pub use super::System;
    pub use super::local_clock;
    pub use super::native::Level;
    #[cfg(all(windows, not(target_env = "gnu")))]
    pub use super::native::{narrow_path, native_path, parent_path};

    #[cfg(windows)]
    pub fn windows_console(error: bool, color: u16, line: &[u8], begin: usize, end: usize) {
        if let Some(label) = line.get(begin..end) {
            super::native::write_console(error, color, line, &line[..begin], label, &line[end..]);
        }
    }
}

/// Write the cached desktop timestamp and its trailing NUL. The file and
/// profiler sinks reuse different portions of these same 19 ASCII bytes.
pub fn local_clock(seconds: i64, text: &mut [u8]) {
    use std::io::Write;
    let mut fields = [0; 6];
    if text.len() < 20 || !native::local_fields(seconds, &mut fields, text) {
        return;
    }
    let [year, month, day, hour, minute, second] = fields;
    write!(
        &mut text[..20],
        "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}\0"
    )
    .expect("desktop timestamp fits 20 bytes");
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
    observe_exit();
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

fn observe_exit() {
    // The CRT retains only a static, non-unwinding function pointer. The
    // callback can run after normal shutdown, or on a library thread.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn atexit(callback: extern "C" fn()) -> libc::c_int;
        safe fn _exit(status: libc::c_int) -> !;
    }

    extern "C" fn library_exit() {
        if end_desktop(true) {
            // Skip static destructors under still-active game threads.
            _exit(libc::EXIT_FAILURE);
        }
    }

    atexit(library_exit);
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
    fn desktop_clock_preserves_the_terminator_and_skips_short_buffers() {
        let mut stamp = [0xff; 21];
        super::ffi::local_clock(1_710_054_000, &mut stamp[..19]);
        assert_eq!(stamp, [0xff; 21]);
        super::ffi::local_clock(1_710_054_000, &mut stamp);
        assert_eq!(&stamp[..5], b"2024-");
        assert_eq!(stamp[7], b'-');
        assert_eq!(stamp[10], b' ');
        assert_eq!(stamp[13], b':');
        assert_eq!(stamp[16], b':');
        assert_eq!(&stamp[19..], &[0, 0xff]);
    }

    #[test]
    fn banner_uses_legacy_date_and_time() {
        assert_eq!(
            super::banner_time(b"2026-02-13 09:08:07\0"),
            "2026/02/13 @ 09:08:07"
        );
    }
}
