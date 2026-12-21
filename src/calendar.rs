//! The score list and the logger share the desktop CRT's timezone rules.
//! Keep the broken-down time private, including its borrowed zone pointer.
use libc::{c_char, tm};

// The i686 MinGW CRT can use either width independently of Rust's libc
// alias. Keep the seconds type and the two CRT entry points in sync.
#[cfg(unix)]
type Seconds = libc::time_t;
#[cfg(all(windows, performous_time32))]
type Seconds = i32;
#[cfg(all(windows, not(performous_time32)))]
type Seconds = i64;
pub(crate) const NARROW_TIME: bool = size_of::<Seconds>() == 4;

#[repr(transparent)]
struct Fields(tm);

// strftime receives only these fixed, terminated patterns. The limit is
// bounded by the backing array, even for an oversized caller buffer.
#[repr(transparent)]
struct Pattern(*const c_char);
#[repr(transparent)]
struct Limit(usize);

const CAPACITY: usize = 256;

// On success the Unix functions return their output argument. View the
// returned zone as a nullable C string for exactly the output borrow.
// Check both the layout and the location of that field against libc.
#[cfg(unix)]
#[repr(C)]
struct ZonedTime<'a> {
    calendar: [libc::c_int; 9],
    offset: libc::c_long,
    zone: abistr::CStrPtr<'a>,
}

#[cfg(unix)]
const _: () = {
    use std::mem::{align_of, offset_of, size_of};
    assert!(size_of::<tm>() == size_of::<ZonedTime>());
    assert!(align_of::<tm>() == align_of::<ZonedTime>());
    assert!(offset_of!(tm, tm_gmtoff) == offset_of!(ZonedTime, offset));
    assert!(offset_of!(tm, tm_zone) == offset_of!(ZonedTime, zone));
};

// SAFETY: the reentrant time functions fill the platform libc::tm supplied
// by the caller. The borrowed zone is copied before the next CRT call.
// Only successful conversions construct Fields. strftime borrows the
// fields and the entire writable array for a single call, with Limit at
// most CAPACITY. All string literals and the time arguments outlive it.
#[allow(unsafe_code)]
unsafe extern "C" {
    #[cfg(unix)]
    safe fn localtime_r<'a>(seconds: &Seconds, fields: &'a mut tm) -> Option<&'a ZonedTime<'a>>;
    #[cfg(unix)]
    safe fn gmtime_r<'a>(seconds: &Seconds, fields: &'a mut tm) -> Option<&'a ZonedTime<'a>>;
    #[cfg(windows)]
    #[cfg_attr(performous_time32, link_name = "_localtime32_s")]
    #[cfg_attr(not(performous_time32), link_name = "_localtime64_s")]
    safe fn localtime_s(fields: &mut tm, seconds: &Seconds) -> libc::c_int;
    #[cfg(windows)]
    #[cfg_attr(performous_time32, link_name = "_gmtime32_s")]
    #[cfg_attr(not(performous_time32), link_name = "_gmtime64_s")]
    safe fn gmtime_s(fields: &mut tm, seconds: &Seconds) -> libc::c_int;
    #[cfg(windows)]
    #[cfg_attr(performous_mingw_time, link_name = "performous_get_timezone")]
    safe fn _get_timezone(west: &mut libc::c_long) -> libc::c_int;
    #[cfg(windows)]
    #[cfg_attr(performous_mingw_time, link_name = "performous_get_dstbias")]
    safe fn _get_dstbias(bias: &mut libc::c_long) -> libc::c_int;
    safe fn strftime(
        out: &mut [u8; CAPACITY],
        limit: Limit,
        pattern: Pattern,
        fields: &Fields,
    ) -> usize;
}

impl Fields {
    fn new(seconds: i64, utc: bool, zone: Option<&mut String>) -> Option<Self> {
        let mut fields = tm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            #[cfg(unix)]
            tm_gmtoff: 0,
            #[cfg(unix)]
            tm_zone: std::ptr::null_mut(),
        };
        let time = seconds as Seconds;
        #[cfg(unix)]
        {
            let time = if utc {
                gmtime_r(&time, &mut fields)
            } else {
                localtime_r(&time, &mut fields)
            }?;
            if let Some(zone) = zone {
                *zone = time.zone.to_string_lossy().into_owned();
            }
            Some(Self(fields))
        }
        #[cfg(windows)]
        {
            let status = if utc {
                gmtime_s(&mut fields, &time)
            } else {
                localtime_s(&mut fields, &time)
            };
            if status != 0 {
                return None;
            }
            let fields = Self(fields);
            if let Some(zone) = zone {
                let mut bytes = [0; CAPACITY];
                let len = strftime(
                    &mut bytes,
                    Limit(CAPACITY),
                    Pattern(c"%Z".as_ptr()),
                    &fields,
                );
                *zone = String::from_utf8_lossy(&bytes[..len]).into_owned();
            }
            Some(fields)
        }
    }

    #[cfg(unix)]
    fn offset(&self) -> i32 {
        self.0.tm_gmtoff as i32
    }

    #[cfg(windows)]
    fn offset(&self) -> i32 {
        let (mut west, mut bias) = (0, 0);
        _get_timezone(&mut west);
        if self.0.tm_isdst != 0 {
            _get_dstbias(&mut bias);
        }
        -west - bias
    }
}

pub(crate) fn local_fields(seconds: i64, fallback: &mut [u8]) -> Option<[i32; 6]> {
    let local = Fields::new(seconds, false, None)?;
    let t = &local.0;
    if !(-900..=8099).contains(&t.tm_year) {
        // Preserve the CRT's partial writes on an out-of-range year.
        let mut bytes = [0; CAPACITY];
        let n = fallback.len().min(CAPACITY);
        bytes[..n].copy_from_slice(&fallback[..n]);
        strftime(
            &mut bytes,
            Limit(n),
            Pattern(c"%Y-%m-%d %H:%M:%S".as_ptr()),
            &local,
        );
        fallback[..n].copy_from_slice(&bytes[..n]);
        return None;
    }
    Some([
        t.tm_year + 1900,
        t.tm_mon + 1,
        t.tm_mday,
        t.tm_hour,
        t.tm_min,
        t.tm_sec,
    ])
}

#[derive(Default)]
pub(crate) struct Calendar {
    pub valid: bool,
    pub year: i32,
    pub month: i32,
    pub day: i32,
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
    pub weekday: i32,
    pub yearday: i32,
    pub offset: i32,
    pub zone: String,
}

impl Calendar {
    pub(crate) fn at(seconds: i64, utc: bool, zone: bool) -> Self {
        let mut name = String::new();
        let Some(fields) = Fields::new(seconds, utc, zone.then_some(&mut name)) else {
            return Self::default();
        };
        let t = &fields.0;
        Self {
            valid: true,
            year: t.tm_year.wrapping_add(1900),
            month: t.tm_mon + 1,
            day: t.tm_mday,
            hour: t.tm_hour,
            minute: t.tm_min,
            second: t.tm_sec,
            weekday: t.tm_wday,
            yearday: t.tm_yday,
            offset: if zone { fields.offset() } else { 0 },
            zone: name,
        }
    }
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn score_zone_preserves_long_custom_abbreviations() {
        // Set TZ only in the child so other date tests can run concurrently.
        const CHILD: &str = "PERFORMOUS_LONG_TZ_TEST";
        let abbreviation = "Z".repeat(4100);
        if std::env::var_os(CHILD).is_some() {
            assert!(Calendar::at(0, false, true).zone == abbreviation);
            return;
        }
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "calendar::tests::score_zone_preserves_long_custom_abbreviations",
            ])
            .env(CHILD, "1")
            .env("TZ", format!("<{abbreviation}>0"))
            .status()
            .unwrap();
        assert!(status.success());
    }
}
