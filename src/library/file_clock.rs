//! Match the desktop standard library's filesystem clock. Cached headers
//! contain raw ticks. Date sorting truncates the signed duration to seconds.
use super::native_path;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

const NANOS: i128 = 1_000_000_000;

#[derive(Clone, Copy)]
struct FileClock {
    epoch: i128,
    nanos_per_tick: i128,
}

const GNU: FileClock = FileClock {
    epoch: 6_437_664_000,
    nanos_per_tick: 1,
}; // 2174
const APPLE: FileClock = FileClock {
    epoch: 0,
    nanos_per_tick: 1,
};
const MSVC: FileClock = FileClock {
    epoch: -11_644_473_600,
    nanos_per_tick: 100,
}; // 1601

const CLOCK: FileClock = if cfg!(target_vendor = "apple") {
    APPLE
} else if cfg!(target_env = "msvc") {
    MSVC
} else {
    GNU
};

impl FileClock {
    fn ticks(self, time: SystemTime) -> i128 {
        let unix = match time.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i128,
            Err(e) => -(e.duration().as_nanos() as i128),
        };
        (unix - self.epoch * NANOS) / self.nanos_per_tick
    }

    fn seconds(self, time: SystemTime) -> i64 {
        (self.ticks(time) / (NANOS / self.nanos_per_tick)) as i64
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
        ffi::{Level, System},
        record,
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
        assert_eq!(GNU.ticks(date), -4_847_663_999_876_543_300);
        assert_eq!(GNU.seconds(date), -4_847_663_999);
        assert_eq!(APPLE.ticks(date), 1_590_000_000_123_456_700);
        assert_eq!(APPLE.seconds(date), 1_590_000_000);
        assert_eq!(MSVC.ticks(date), 132_344_736_001_234_567);
        assert_eq!(MSVC.seconds(date), 13_234_473_600);
        let before = UNIX_EPOCH - Duration::from_millis(800);
        assert_eq!(GNU.seconds(before), -6_437_664_000);
        assert_eq!(APPLE.seconds(before), 0);
        assert_eq!(MSVC.seconds(before), 11_644_473_599);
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
