//! High scores use the desktop time zone and the classic calendar names
//! of the original format call, which receives no explicit locale.
use crate::calendar::Calendar;
use crate::fields::{Alignment, field_width};
use std::fmt::Write;

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const INVALID: &str = "invalid format";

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
    // Restrict arithmetic to seconds that fit every supported system
    // clock. Older dates and out-of-range values keep the platform's
    // behavior, including the Windows CRT errors for negative time_t.
    fn utc(timestamp: i64) -> Option<Self> {
        let max = if crate::calendar::NARROW_TIME {
            i64::from(i32::MAX)
        } else {
            i64::MAX / 1_000_000_000
        };
        if !(0..=max).contains(&timestamp) {
            return None;
        }
        let days = (timestamp / 86_400) as i32;
        let seconds = (timestamp % 86_400) as i32;

        fn days_before(year: i32) -> i32 {
            let y = year - 1;
            365 * y + y / 4 - y / 100 + y / 400
        }
        // Fewer than 365 leap days elapse in this range, so the estimate
        // is either exact or one year ahead.
        let mut year = 1970 + days / 365;
        let ordinal = days + days_before(1970);
        if days_before(year) > ordinal {
            year -= 1;
        }
        let mut day = ordinal - days_before(year);
        let february = if days_before(year + 1) - days_before(year) == 366 {
            29
        } else {
            28
        };
        let mut month = 1;
        for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
            if day < length {
                break;
            }
            day -= length;
            month += 1;
        }
        Some(Self {
            valid: true,
            year,
            month,
            day: day + 1,
            hour: seconds / 3600,
            minute: seconds / 60 % 60,
            second: seconds % 60,
            weekday: (days + 4) % 7,
            yearday: ordinal - days_before(year),
            ..Self::default()
        })
    }

    fn iso_week(&self) -> (i32, i32) {
        // Thursday determines which year owns the week.
        let mut year = self.year;
        let mut thursday = self.yearday + 3 - (self.weekday + 6) % 7;
        let days = |year| {
            if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) {
                366
            } else {
                365
            }
        };
        if thursday < 0 {
            year -= 1;
            thursday += days(year);
        } else if thursday >= days(year) {
            thursday -= days(year);
            year += 1;
        }
        (year, thursday / 7 + 1)
    }

    fn render(&self, pattern: &str, out: &mut String) -> Result<(), &'static str> {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            weekday,
            yearday,
            ..
        } = *self;
        let hour12 = (hour + 11) % 12 + 1;
        let period = if hour < 12 { "AM" } else { "PM" };
        let month_name = MONTHS
            .get((month - 1) as usize)
            .ok_or("time_t value out of range")?;
        let weekday_name = WEEKDAYS
            .get(weekday as usize)
            .ok_or("time_t value out of range")?;
        let mut chars = pattern.chars();
        let mut padding = '0';
        while let Some(c) = chars.next() {
            if c != '%' {
                if c == '}' {
                    return Err("unmatched '}' in format string");
                }
                out.push(c);
                continue;
            }
            let mut field = chars.next().ok_or(INVALID)?;
            if matches!(field, '_' | '-' | '0') {
                padding = field;
                field = chars.next().ok_or(INVALID)?;
            }
            let modifier = field;
            if matches!(modifier, 'E' | 'O') {
                field = chars.next().ok_or(INVALID)?;
                let valid = if modifier == 'E' {
                    "YyCcxXz"
                } else {
                    "ymUWVdewuHIMSZz"
                };
                if !valid.contains(field) {
                    return Err(INVALID);
                }
            }
            match field {
                'Y' => write!(out, "{year:04}"),
                'y' => write!(out, "{:02}", year % 100),
                'C' => write!(out, "{:02}", year / 100),
                'm' => write!(out, "{month:02}"),
                'd' => write!(out, "{day:02}"),
                'e' => write!(out, "{day:2}"),
                'H' | 'I' | 'M' | 'S' => {
                    let value = match field {
                        'H' => hour,
                        'I' => hour12,
                        'M' => minute,
                        _ => second,
                    };
                    match padding {
                        '-' => write!(out, "{value}"),
                        '_' => write!(out, "{value:2}"),
                        _ => write!(out, "{value:02}"),
                    }
                }
                'a' => out.write_str(&weekday_name[..3]),
                'A' => out.write_str(weekday_name),
                'b' | 'h' => out.write_str(&month_name[..3]),
                'B' => out.write_str(month_name),
                'w' => write!(out, "{weekday}"),
                'u' => write!(out, "{}", (weekday + 6) % 7 + 1),
                'j' => write!(out, "{:03}", yearday + 1),
                'U' => write!(out, "{:02}", (yearday + 7 - weekday) / 7),
                'W' => write!(out, "{:02}", (yearday + 7 - (weekday + 6) % 7) / 7),
                'G' => write!(out, "{:04}", self.iso_week().0),
                'g' => write!(out, "{:02}", self.iso_week().0 % 100),
                'V' => write!(out, "{:02}", self.iso_week().1),
                'c' => write!(
                    out,
                    "{} {} {day:2} {hour:02}:{minute:02}:{second:02} {year:04}",
                    &weekday_name[..3],
                    &month_name[..3]
                ),
                'D' | 'x' => write!(out, "{month:02}/{day:02}/{:02}", year % 100),
                'F' => write!(out, "{year:04}-{month:02}-{day:02}"),
                'R' => write!(out, "{hour:02}:{minute:02}"),
                'T' | 'X' => write!(out, "{hour:02}:{minute:02}:{second:02}"),
                'r' => write!(out, "{hour12:02}:{minute:02}:{second:02} {period}"),
                'p' => out.write_str(period),
                'Z' => out.write_str(&self.zone),
                'z' => {
                    let minutes = self.offset.unsigned_abs() / 60;
                    let sign = if self.offset < 0 { '-' } else { '+' };
                    let colon = if modifier == 'z' { "" } else { ":" };
                    write!(out, "{sign}{:02}{colon}{:02}", minutes / 60, minutes % 60)
                }
                '%' => out.write_char('%'),
                'n' => out.write_char('\n'),
                't' => out.write_char('\t'),
                'q' | 'Q' => return Err("no format"),
                _ => return Err(INVALID),
            }
            .expect("writing to a String");
        }
        Ok(())
    }
}

pub(crate) struct DateColumn<'a> {
    pattern: &'a str,
    zone: bool,
    text: String,
}

impl<'a> DateColumn<'a> {
    pub(crate) fn new(pattern: &'a str) -> Self {
        Self {
            pattern,
            zone: pattern.contains(['z', 'Z']),
            text: String::new(),
        }
    }

    fn write_with(
        &mut self,
        timestamp: i64,
        utc: bool,
        mut calendar: impl FnMut(bool, bool) -> Result<Calendar, String>,
    ) -> Result<(), String> {
        let local = if utc {
            None
        } else {
            let fields = calendar(false, self.zone)?;
            fields.valid.then_some(fields)
        };
        let fields = if let Some(fields) = local {
            fields
        } else if !self.zone
            && let Some(fields) = Calendar::utc(timestamp)
        {
            fields
        } else {
            calendar(true, self.zone)?
        };
        if !fields.valid {
            return Err("time_t value out of range".into());
        }
        let mut pattern = self.pattern;
        let alignment = Alignment::parse(&mut pattern);
        let width = field_width(&mut pattern)?;
        if !pattern.is_empty() && !pattern.starts_with('%') {
            return Err(match pattern.chars().next() {
                Some('{') => "argument not found",
                Some('}') => "unmatched '}' in format string",
                _ => INVALID,
            }
            .into());
        }
        self.text.clear();
        if width == 0 {
            fields.render(pattern, &mut self.text)?;
        } else {
            let mut text = String::new();
            fields.render(pattern, &mut text)?;
            alignment.pad(&mut self.text, &text, width, '<')?;
        }
        Ok(())
    }

    pub(crate) fn display(&mut self, timestamp: i64, utc: bool) -> Result<&str, String> {
        let timestamp = clock_seconds(timestamp);
        self.write_with(timestamp, utc, |universal, zone| {
            Ok(Calendar::at(timestamp, universal, zone))
        })?;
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
            column
                .write_with(timestamp, true, |_, _| panic!("unnecessary native lookup"))
                .unwrap();
            assert_eq!(column.text, expected);
        }
    }

    #[test]
    fn score_dates_after_2038_follow_the_crt_time_width() {
        let timestamp = 4_107_542_400;
        let fields = Calendar::at(timestamp, true, false);
        if crate::calendar::NARROW_TIME {
            assert!(Calendar::utc(timestamp).is_none());
            let wrapped = Calendar::at(timestamp as i32 as i64, true, false);
            assert_eq!(fields.valid, wrapped.valid);
            assert_eq!(fields.year, wrapped.year);
        } else {
            assert!(fields.valid);
            assert_eq!((fields.year, fields.month, fields.day), (2100, 3, 1));
        }
    }

    #[test]
    fn score_dates_retain_the_selected_spacing_and_retry_unavailable_local_time() {
        for (pattern, expected) in [
            ("%H:%M %d.%m.%Y", "03:04 29.02.2024"),
            ("%H:%M %m/%d/%Y ", "03:04 02/29/2024 "),
            ("%Y-%m-%d %H:%M", "2024-02-29 03:04"),
            ("%D %R", "02/29/24 03:04"),
            ("%c", "Thu Feb 29 03:04:05 2024"),
            ("%X %a %b %Y", "03:04:05 Thu Feb 2024"),
            ("%T %F", "03:04:05 2024-02-29"),
            ("%%  Date", "%  Date"),
        ] {
            let mut calls = Vec::new();
            let mut column = DateColumn::new(pattern);
            column
                .write_with(-1, false, |utc, zone| {
                    calls.push(utc);
                    assert!(!zone);
                    Ok(if utc {
                        Calendar {
                            valid: true,
                            year: 2024,
                            month: 2,
                            day: 29,
                            hour: 3,
                            minute: 4,
                            second: 5,
                            weekday: 4,
                            ..Calendar::default()
                        }
                    } else {
                        Calendar::default()
                    })
                })
                .unwrap();
            assert_eq!(calls, [false, true]);
            assert_eq!(column.text, expected);
        }
    }

    #[test]
    fn classic_names_zone_and_iso_week_boundaries_match_the_desktop() {
        for (timestamp, expected) in [
            (0, "1970-01-4"),
            (1609459200, "2020-53-5"),
            (1640995200, "2021-52-6"),
            (1704067200, "2024-01-1"),
        ] {
            assert_eq!(format_date(timestamp, "%G-%V-%u", true).unwrap(), expected);
        }
        assert_eq!(
            format_date(7260, "%c %r %j %A %B", true).unwrap(),
            "Thu Jan  1 02:01:00 1970 02:01:00 AM 001 Thursday January"
        );
        let mut date = DateColumn::new("%Z %z %Ez %Oz");
        date.write_with(0, false, |utc, zone| {
            assert!(zone && !utc);
            Ok(Calendar {
                zone: "NST".into(),
                offset: -12600,
                ..Calendar::utc(0).unwrap()
            })
        })
        .unwrap();
        assert_eq!(date.text, "NST -0330 -03:30 -03:30");
        for bad in ["%", "%E", "%s", "{", "}", "%Q"] {
            assert!(format_date(0, bad, true).is_err());
        }
    }
}
