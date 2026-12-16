//! Buffered desktop logs and diagnostics from native libraries.
mod file;
mod redirect;
mod terminal;
mod worker;
pub use file::{LogFile, open_log};
use redirect::{DesktopLog, StderrPipe};
pub use redirect::{Redirect, redirect};
pub(crate) use worker::record_message;
pub use worker::{active, fatal, finish, level, profile, record, start, stop, writing_file};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ProfileAction {
    Unavailable,
    Start,
    Stop,
}

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "logging")]
pub mod ffi {
    #[repr(u8)]
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum System {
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
    }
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
        #[cfg(windows)]
        fn parent_path(path: &[u8]) -> Result<Vec<u8>>;
        #[cfg(windows)]
        fn narrow_path(path: &[u8]) -> Result<Vec<u8>>;
        #[cfg(windows)]
        fn windows_console(error: bool, color: u16, line: &[u8], begin: usize, end: usize);
    }

    // SAFETY: installation only duplicates the borrowed pipe handle. Dropping
    // this unique owner restores the desktop stream and closes its duplicate.
    unsafe extern "C++" {
        type NativeStderr;
        fn install(self: Pin<&mut NativeStderr>, pipe: &StderrPipe) -> bool;
    }

    extern "Rust" {
        type StderrPipe;
        fn endpoint(self: &StderrPipe) -> usize;
        type DesktopLog;
        fn start_desktop(
            package: &str,
            version: &str,
            level: Level,
            sink: UniquePtr<NativeStderr>,
        ) -> Result<Box<DesktopLog>>;
        fn end_desktop(log: Box<DesktopLog>, unexpected: bool);
        fn record(system: System, level: Level, message: &[u8]);
    }
}

fn banner_time(clock: &[u8; 20]) -> String {
    let text = String::from_utf8_lossy(&clock[..19]);
    text.replace('-', "/").replace(' ', " @ ")
}

fn start_desktop(
    package: &str,
    version: &str,
    level: ffi::Level,
    sink: cxx::UniquePtr<ffi::NativeStderr>,
) -> std::io::Result<Box<DesktopLog>> {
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
    Ok(DesktopLog::new(sink))
}

fn end_desktop(log: Box<DesktopLog>, unexpected: bool) {
    drop(log);
    if unexpected {
        record(
            ffi::System::STDERR,
            ffi::Level::Error,
            b"A library ended Performous, see the messages above.",
        );
    }
    finish();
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
