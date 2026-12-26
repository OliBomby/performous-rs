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
#[cfg(test)]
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

// SAFETY: the reentrant time functions fill the platform libc::tm supplied
// by the caller. Only the return pointer’s nullness is used.
// Only successful conversions construct Fields. strftime borrows the
// fields and the entire writable array for a single call, with Limit at
// most CAPACITY. All string literals and the time arguments outlive it.
#[allow(unsafe_code)]
unsafe extern "C" {
    #[cfg(unix)]
    safe fn localtime_r(seconds: &Seconds, fields: &mut tm) -> Option<std::ptr::NonNull<tm>>;
    #[cfg(unix)]
    safe fn gmtime_r(seconds: &Seconds, fields: &mut tm) -> Option<std::ptr::NonNull<tm>>;
    #[cfg(windows)]
    #[cfg_attr(performous_time32, link_name = "_localtime32_s")]
    #[cfg_attr(not(performous_time32), link_name = "_localtime64_s")]
    safe fn localtime_s(fields: &mut tm, seconds: &Seconds) -> libc::c_int;
    #[cfg(windows)]
    #[cfg_attr(performous_time32, link_name = "_gmtime32_s")]
    #[cfg_attr(not(performous_time32), link_name = "_gmtime64_s")]
    safe fn gmtime_s(fields: &mut tm, seconds: &Seconds) -> libc::c_int;
    safe fn strftime(out: &mut [u8; CAPACITY], limit: Limit, pattern: Pattern, fields: &Fields) -> usize;
}

impl Fields {
    fn new(seconds: i64, utc: bool) -> Option<Self> {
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
            if utc {
                gmtime_r(&time, &mut fields)
            } else {
                localtime_r(&time, &mut fields)
            }?;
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
            Some(Self(fields))
        }
    }
}

pub(crate) fn local_fields(seconds: i64, fallback: &mut [u8]) -> Option<[i32; 6]> {
    let local = Fields::new(seconds, false)?;
    let t = &local.0;
    if !(-900..=8099).contains(&t.tm_year) {
        // Preserve the CRT's partial writes on an out-of-range year.
        let mut bytes = [0; CAPACITY];
        let n = fallback.len().min(CAPACITY);
        bytes[..n].copy_from_slice(&fallback[..n]);
        strftime(&mut bytes, Limit(n), Pattern(c"%Y-%m-%d %H:%M:%S".as_ptr()), &local);
        fallback[..n].copy_from_slice(&bytes[..n]);
        return None;
    }
    Some([t.tm_year + 1900, t.tm_mon + 1, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec])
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
}

impl Calendar {
    pub(crate) fn at(seconds: i64, utc: bool) -> Self {
        let Some(fields) = Fields::new(seconds, utc) else {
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
        }
    }
}
