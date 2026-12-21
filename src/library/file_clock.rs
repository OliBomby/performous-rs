//! Match the desktop standard library's filesystem clock. Cached headers
//! contain raw ticks. Date sorting truncates the signed duration to seconds.
use super::native_path;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

const NANOS: i128 = 1_000_000_000;

#[derive(Clone, Copy)]
enum FileClock {
    Gnu,
    MinGw,
    Libcxx,
    Msvc,
}

const CLOCK: FileClock = if cfg!(performous_libcxx) {
    FileClock::Libcxx
} else if cfg!(target_env = "msvc") {
    FileClock::Msvc
} else if cfg!(windows) {
    FileClock::MinGw
} else {
    FileClock::Gnu
};

impl FileClock {
    fn ticks(self, time: SystemTime) -> i128 {
        // libstdc++ counts nanoseconds from 2174. Its MinGW stat
        // supplies whole Unix seconds and reports zero before 1970.
        const GNU_EPOCH: i128 = 6_437_664_000;
        let unix = match time.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i128,
            Err(e) => -(e.duration().as_nanos() as i128),
        };
        match self {
            Self::Gnu => unix - GNU_EPOCH * NANOS,
            Self::MinGw => (unix.max(0) / NANOS - GNU_EPOCH) * NANOS,
            Self::Libcxx => unix,
            Self::Msvc => (unix + 11_644_473_600 * NANOS) / 100,
        }
    }

    fn seconds(self, time: SystemTime) -> i64 {
        let frequency = if matches!(self, Self::Msvc) {
            10_000_000
        } else {
            NANOS
        };
        (self.ticks(time) / frequency) as i64
    }
}

fn modified(path: &[u8]) -> io::Result<SystemTime> {
    native_path(path)?.metadata()?.modified()
}

fn reason(error: &io::Error) -> String {
    let mut text = error.to_string();
    if error.raw_os_error().is_some()
        && let Some(i) = text.rfind(" (os error ")
    {
        text.truncate(i);
    }
    text
}

pub(super) fn write_time(path: &[u8]) -> io::Result<i64> {
    modified(path)
        .map(|time| CLOCK.ticks(time) as i64)
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "filesystem error: cannot get file time: {} [{}]",
                    reason(&error),
                    String::from_utf8_lossy(path)
                ),
            )
        })
}

// Only regular files in the folder slot supply a header timestamp. Use
// the same stat for the type and timestamp if a file is being replaced.
pub(super) fn folder_time(folder: &[u8]) -> io::Result<i64> {
    match native_path(folder)?.metadata() {
        Ok(meta) if meta.is_file() => Ok(CLOCK.ticks(meta.modified()?) as i64),
        Ok(_) => Ok(0),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(0)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn sort_time(folder: &[u8]) -> io::Result<i64> {
    use crate::logging::{
        record,
        types::{Level, System},
    };
    match modified(folder) {
        Ok(time) => Ok(CLOCK.seconds(time)),
        Err(error) => {
            let path = crate::assets::locations().label_bytes(folder)?;
            let message = [
                b"Cannot read file time for ".as_slice(),
                &path,
                b", error=",
                reason(&error).as_bytes(),
            ]
            .concat();
            record(System::SONGS, Level::Warning, &message);
            Ok(0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn date_sort_truncates_after_converting_to_the_file_epoch() {
        let date = UNIX_EPOCH + Duration::new(1_590_000_000, 123_456_700);
        assert_eq!(FileClock::Gnu.ticks(date), -4_847_663_999_876_543_300);
        assert_eq!(FileClock::Gnu.seconds(date), -4_847_663_999);
        assert_eq!(FileClock::Libcxx.ticks(date), 1_590_000_000_123_456_700);
        assert_eq!(FileClock::Libcxx.seconds(date), 1_590_000_000);
        #[cfg(performous_libcxx)]
        assert_eq!(CLOCK.ticks(date), 1_590_000_000_123_456_700);
        assert_eq!(FileClock::Msvc.ticks(date), 132_344_736_001_234_567);
        assert_eq!(FileClock::Msvc.seconds(date), 13_234_473_600);
        let before = UNIX_EPOCH - Duration::from_millis(800);
        assert_eq!(FileClock::Gnu.seconds(before), -6_437_664_000);
        assert_eq!(FileClock::Libcxx.seconds(before), 0);
        assert_eq!(FileClock::Msvc.seconds(before), 11_644_473_599);
    }

    #[test]
    fn mingw_coarsens_file_and_folder_dates_before_epoch_conversion() {
        let clock = FileClock::MinGw;
        let date = UNIX_EPOCH + Duration::new(1_590_000_000, 123_456_700);
        assert_eq!(clock.ticks(date), -4_847_664_000_000_000_000);
        assert_eq!(clock.seconds(date), -4_847_664_000);
        assert_eq!(
            clock.seconds(date),
            clock.seconds(date - Duration::from_millis(100))
        );
        assert_eq!(
            clock.ticks(UNIX_EPOCH - Duration::from_secs(3)),
            clock.ticks(UNIX_EPOCH)
        );
    }

    #[test]
    fn header_only_caches_regular_files_but_scan_reports_disappearance() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = root.join("Cargo.toml");
        let bytes = file.as_os_str().as_encoded_bytes();
        assert_eq!(folder_time(bytes).unwrap(), write_time(bytes).unwrap());
        assert_eq!(folder_time(root.as_os_str().as_encoded_bytes()).unwrap(), 0);
        let absent = root.join("nonexistent-clock-fixture");
        let bytes = absent.as_os_str().as_encoded_bytes();
        assert_eq!(folder_time(bytes).unwrap(), 0);
        let error = write_time(bytes).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains("nonexistent-clock-fixture]"));
    }
}
