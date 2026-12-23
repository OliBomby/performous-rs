//! Buffered desktop logs and diagnostics from native libraries.
mod file;
mod redirect;
mod terminal;
#[cfg(windows)]
mod windows;
mod worker;
pub use file::{LogFile, open_log};
use redirect::DesktopCapture;
#[cfg(windows)]
pub(crate) use windows::crt::connect_console;

pub use redirect::Redirect;
use std::sync::Mutex;
pub(crate) use worker::record_message;
pub use worker::{active, fatal, finish, level, profile, record, start, stop, writing_file};

#[cfg(windows)]
pub(crate) fn console_write(error: bool, bytes: &[u8]) {
    if error
        && CAPTURE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|capture| capture.diagnostic(bytes))
    {
        return;
    }
    windows::crt::print(error, bytes);
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ProfileAction {
    Unavailable,
    Start,
    Stop,
}

// Use one ordered list for trace startup and each record's label.
// System names are part of the Performous log format.
macro_rules! log_systems {
    ($($name:ident => $label:literal),+ $(,)?) => {
        #[derive(Debug, Copy, Clone, PartialEq, Eq)]
        pub enum System { $($name),+ }

        impl System {
            const ALL: &'static [Self] = &[$(Self::$name),+];
            fn name(self) -> &'static str {
                match self { $(Self::$name => $label),+ }
            }
        }
    };
}

log_systems!(
    Audio => "AUDIO",
    Config => "CONFIG",
    Controllers => "CONTROLLERS",
    Dancing => "DANCING",
    Database => "DATABASE",
    Engine => "ENGINE",
    Ffmpeg => "FFMPEG",
    Filesystem => "FILESYSTEM",
    I18n => "I18N",
    Image => "IMAGE",
    Instruments => "INSTRUMENTS",
    Json => "JSON",
    Logger => "LOGGER",
    Midi => "MIDI",
    OpenGl => "OPENGL",
    Profiler => "PROFILER",
    Singing => "SINGING",
    SongCache => "SONGCACHE",
    SongParser => "SONGPARSER",
    Songs => "SONGS",
    Stderr => "STDERR",
    Text => "TEXT",
    Webcam => "WEBCAM",
    WebServer => "WEBSERVER",
);

pub mod types {
    #[repr(u8)]
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Level {
        Trace,
        Debug,
        Info,
        Notice,
        Warning,
        Error,
        Off,
    }

    pub use super::System;
    pub(crate) use super::local_clock;
}

/// Write the cached desktop timestamp and its trailing NUL. The file and
/// profiler sinks reuse different portions of these same 19 ASCII bytes.
pub(crate) fn local_clock(seconds: i64, text: &mut [u8]) {
    use std::io::Write;
    if text.len() < 20 {
        return;
    }
    let Some([year, month, day, hour, minute, second]) =
        crate::calendar::local_fields(seconds, text)
    else {
        return;
    };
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
    level: types::Level,
) -> std::io::Result<DesktopLog> {
    let mut capture = CAPTURE.lock().unwrap_or_else(|e| e.into_inner());
    if capture.is_some() {
        return Err(std::io::Error::other("Logger already running"));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut clock = [0; 20];
    types::local_clock(now.as_secs() as i64, &mut clock);
    let cache = &crate::assets::locations().cache;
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
            types::System::Stderr,
            types::Level::Error,
            b"A library ended Performous, see the messages above.",
        );
    }
    finish();
    true
}

pub(crate) fn toggle_profile(enabled: bool) -> std::io::Result<()> {
    use types::{Level, System};
    match profile(enabled) {
        ProfileAction::Start => {
            let paths = crate::assets::locations();
            let name = paths.cache.join("profiler.txt");
            let mut message = b"Starting profiler... saving log at=".to_vec();
            message.extend(paths.label(&name.into())?);
            record(System::Logger, Level::Notice, &message);
        }
        ProfileAction::Stop => record(System::Logger, Level::Notice, b"Stopping profiler..."),
        ProfileAction::Unavailable => {}
    }
    Ok(())
}

#[cfg(test)]
mod desktop_tests {
    #[test]
    fn desktop_clock_preserves_the_terminator_and_skips_short_buffers() {
        let mut stamp = [0xff; 21];
        super::types::local_clock(1_710_054_000, &mut stamp[..19]);
        assert_eq!(stamp, [0xff; 21]);
        super::types::local_clock(1_710_054_000, &mut stamp);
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
