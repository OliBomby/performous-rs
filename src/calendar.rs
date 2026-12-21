//! The score list and the logger share the desktop CRT's timezone rules.
//! Keep the broken-down time private, including its borrowed zone pointer.
use libc::{c_char, time_t, tm};

#[repr(transparent)]
struct Fields(tm);

// strftime receives only these fixed, terminated patterns. The limit is
// bounded by the backing array, even for an oversized caller buffer.
#[repr(transparent)]
struct Pattern(*const c_char);
#[repr(transparent)]
struct Limit(usize);

const CAPACITY: usize = 4096;

// SAFETY: the reentrant time functions fill the platform libc::tm supplied
// by the caller. Their return pointers are used only to detect failure.
// Only successful conversions construct Fields. strftime borrows the
// fields and the entire writable array for a single call, with Limit at
// most CAPACITY. All string literals and the time arguments outlive it.
#[allow(unsafe_code)]
unsafe extern "C" {
    #[cfg(unix)]
    safe fn localtime_r(seconds: &time_t, fields: &mut tm) -> *mut tm;
    #[cfg(unix)]
    safe fn gmtime_r(seconds: &time_t, fields: &mut tm) -> *mut tm;
    #[cfg(windows)]
    safe fn _localtime64_s(fields: &mut tm, seconds: &i64) -> libc::c_int;
    #[cfg(windows)]
    safe fn _gmtime64_s(fields: &mut tm, seconds: &i64) -> libc::c_int;
    #[cfg(windows)]
    safe fn _get_timezone(west: &mut libc::c_long) -> libc::c_int;
    #[cfg(windows)]
    safe fn _get_dstbias(bias: &mut libc::c_long) -> libc::c_int;
    safe fn strftime(
        out: &mut [u8; CAPACITY],
        limit: Limit,
        pattern: Pattern,
        fields: &Fields,
    ) -> usize;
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
        let time = seconds as time_t;
        #[cfg(unix)]
        let valid = if utc {
            !gmtime_r(&time, &mut fields).is_null()
        } else {
            !localtime_r(&time, &mut fields).is_null()
        };
        #[cfg(windows)]
        let valid = if utc {
            _gmtime64_s(&mut fields, &(time as i64)) == 0
        } else {
            _localtime64_s(&mut fields, &(time as i64)) == 0
        };
        valid.then_some(Self(fields))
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

    fn zone(&self) -> String {
        #[cfg(unix)]
        if self.0.tm_zone.is_null() {
            return String::new();
        }
        let mut bytes = [0; CAPACITY];
        let limit = if cfg!(windows) { 256 } else { CAPACITY };
        let len = strftime(&mut bytes, Limit(limit), Pattern(c"%Z".as_ptr()), self);
        String::from_utf8_lossy(&bytes[..len]).into_owned()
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
            yearday: t.tm_yday,
            offset: if zone { fields.offset() } else { 0 },
            zone: if zone { fields.zone() } else { String::new() },
        }
    }
}
