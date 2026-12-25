//! High scores use the desktop time zone and the classic calendar names
//! of the original format call, which receives no explicit locale.
use crate::calendar::Calendar;

use std::fmt::Write;

// Score times originally passed through a signed 64-bit system_clock
// duration before conversion to time_t. Preserve the target's tick period,
// including truncation after overflow on imported extreme timestamps.
fn clock_seconds(seconds: i64) -> i64 {
    let ticks = if cfg!(performous_libcxx) {
        1_000_000
    } else if cfg!(target_env = "msvc") {
        10_000_000
    } else {
        1_000_000_000
    };
    seconds.wrapping_mul(ticks) / ticks
}

impl Calendar {
    fn render(&self, pattern: &str, out: &mut String) -> Result<(), String> {
        let (y, m, d, h, min, s) = (self.year, self.month, self.day, self.hour, self.minute, self.second);
        match pattern {
            "%H:%M %d.%m.%Y" => write!(out, "{h:02}:{min:02} {d:02}.{m:02}.{y:04}"),
            "%H:%M %m/%d/%Y " => write!(out, "{h:02}:{min:02} {m:02}/{d:02}/{y:04} "),
            "%Y-%m-%d %H:%M" => write!(out, "{y:04}-{m:02}-{d:02} {h:02}:{min:02}"),
            "%F %T" => write!(out, "{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02}"),
            _ => {
                let days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
                let months = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
                ];
                let wd = days.get(self.weekday as usize).ok_or("time_t value out of range")?;
                let mon = months.get((m - 1) as usize).ok_or("time_t value out of range")?;
                write!(out, "{wd} {mon} {d:2} {h:02}:{min:02}:{s:02} {y:04}")
            }
        }
        .expect("writing to a String");
        Ok(())
    }
}
pub(crate) struct DateColumn<'a> {
    pattern: &'a str,
    text: String,
}

impl<'a> DateColumn<'a> {
    pub(crate) fn new(pattern: &'a str) -> Self {
        Self {
            pattern,
            text: String::new(),
        }
    }

    pub(crate) fn display(&mut self, timestamp: i64, utc: bool) -> Result<&str, String> {
        let timestamp = clock_seconds(timestamp);
        let mut fields = Calendar::at(timestamp, utc);
        if !fields.valid && !utc {
            fields = Calendar::at(timestamp, true);
        }
        if !fields.valid {
            return Err("time_t value out of range".into());
        }
        self.text.clear();
        fields.render(self.pattern, &mut self.text)?;
        Ok(&self.text)
    }
}

#[cfg(test)]
fn format_date(timestamp: i64, pattern: &str, utc: bool) -> Result<String, String> {
    let mut column = DateColumn::new(pattern);
    column.display(timestamp, utc)?;
    Ok(column.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn score_seconds_pass_through_the_host_clock_before_the_calendar() {
        // Every supported clock uses an even number of ticks per second.
        assert_eq!(
            format_date(i64::MIN + 7260, "%F %T", true).unwrap(),
            "1970-01-01 02:01:00"
        );
        // One second past the last full second wraps to a negative
        // fractional second. The CRT conversion truncates toward zero.
        let (limit, wrapped) = if cfg!(performous_libcxx) {
            (9_223_372_036_854, -9_223_372_036_854)
        } else if cfg!(target_env = "msvc") {
            (922_337_203_685, -922_337_203_684)
        } else {
            (9_223_372_036, -9_223_372_036)
        };
        assert_eq!(clock_seconds(limit), limit);
        assert_eq!(clock_seconds(limit + 1), wrapped);
        assert_eq!(
            format_date(limit + 1, "%F %T", true),
            format_date(wrapped, "%F %T", true)
        );
    }

    #[test]
    fn utc_score_dates_cover_leap_years_and_reuse_the_column() {
        let mut column = DateColumn::new("%F %T");
        for (timestamp, expected) in [
            (0, "1970-01-01 00:00:00"),
            (951_782_400, "2000-02-29 00:00:00"),
            (2_147_483_647, "2038-01-19 03:14:07"),
            (4_107_542_399, "2100-02-28 23:59:59"),
            (4_107_542_400, "2100-03-01 00:00:00"),
            (9_223_372_036, "2262-04-11 23:47:16"),
        ] {
            if crate::calendar::NARROW_TIME && timestamp > i32::MAX as i64 {
                continue;
            }
            column.display(timestamp, true).unwrap();
            assert_eq!(column.text, expected);
        }
    }

    #[test]
    fn score_dates_after_2038_follow_the_crt_time_width() {
        let timestamp = 4_107_542_400;
        let fields = Calendar::at(timestamp, true);
        if crate::calendar::NARROW_TIME {
            let wrapped = Calendar::at(timestamp as i32 as i64, true);
            assert_eq!(fields.valid, wrapped.valid);
            assert_eq!(fields.year, wrapped.year);
        } else {
            assert!(fields.valid);
            assert_eq!((fields.year, fields.month, fields.day), (2100, 3, 1));
        }
    }
}
#[test]
fn schema_formats_keep_spacing_and_unknown_formats_fall_back_to_default() {
    for (pat, expected) in [
        ("%H:%M %d.%m.%Y", "02:01 01.01.1970"),
        ("%H:%M %m/%d/%Y ", "02:01 01/01/1970 "),
        ("%Y-%m-%d %H:%M", "1970-01-01 02:01"),
        ("%Q", "Thu Jan  1 02:01:00 1970"),
        ("%c", "Thu Jan  1 02:01:00 1970"),
    ] {
        assert_eq!(format_date(7260, pat, true).unwrap(), expected);
    }
}
