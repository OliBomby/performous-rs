//! High-score dates follow the system time zone. Numeric fields are
//! independent of the language, while names and %c use the active locale.
use super::ffi::{Calendar, Text};
use std::fmt::Write;

fn numeric(pattern: &str) -> bool {
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        match c {
            '%' if !matches!(
                chars.next(),
                Some('Y' | 'y' | 'm' | 'd' | 'H' | 'M' | 'S' | 'D' | 'F' | 'R' | 'T' | '%')
            ) =>
            {
                return false;
            }
            '{' | '}' => return false,
            _ => {}
        }
    }
    true
}

impl Calendar {
    // Restrict arithmetic to seconds that fit every supported system
    // clock. Older dates and out-of-range values keep the platform's
    // behavior, including the Windows CRT errors for negative time_t.
    fn utc(timestamp: i64) -> Option<Self> {
        let max = if cfg!(target_pointer_width = "32") {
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
            localized: String::new(),
        })
    }

    fn render(self, pattern: &str, out: &mut String) {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            ..
        } = self;
        out.clear();
        out.reserve(pattern.len() + 8);
        let mut chars = pattern.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('Y') => write!(out, "{year:04}"),
                Some('y') => write!(out, "{:02}", year % 100),
                Some('m') => write!(out, "{month:02}"),
                Some('d') => write!(out, "{day:02}"),
                Some('H') => write!(out, "{hour:02}"),
                Some('M') => write!(out, "{minute:02}"),
                Some('S') => write!(out, "{second:02}"),
                Some('D') => write!(out, "{month:02}/{day:02}/{:02}", year % 100),
                Some('F') => write!(out, "{year:04}-{month:02}-{day:02}"),
                Some('R') => write!(out, "{hour:02}:{minute:02}"),
                Some('T') => write!(out, "{hour:02}:{minute:02}:{second:02}"),
                Some('%') => out.write_char('%'),
                _ => unreachable!("checked numeric pattern"),
            }
            .expect("writing to a String");
        }
    }
}

/// A score panel uses the same date pattern and scratch buffer for each row.
pub(crate) struct DateColumn<'a> {
    pattern: &'a str,
    numeric: bool,
    text: String,
}

impl<'a> DateColumn<'a> {
    pub(crate) fn new(pattern: &'a str) -> Self {
        Self {
            pattern,
            numeric: numeric(pattern),
            text: String::new(),
        }
    }

    fn write_with<E>(
        &mut self,
        timestamp: i64,
        utc: bool,
        mut calendar: impl FnMut(bool, &str) -> Result<Calendar, E>,
    ) -> Result<(), E> {
        let native = if self.numeric { "" } else { self.pattern };
        let local = if utc {
            None
        } else {
            let fields = calendar(false, native)?;
            fields.valid.then_some(fields)
        };
        let fields = if let Some(fields) = local {
            fields
        } else if self.numeric
            && let Some(fields) = Calendar::utc(timestamp)
        {
            fields
        } else {
            calendar(true, native)?
        };
        if self.numeric {
            fields.render(self.pattern, &mut self.text);
        } else {
            self.text = fields.localized;
        }
        Ok(())
    }

    pub(crate) fn display(
        &mut self,
        locale: &Text,
        timestamp: i64,
        utc: bool,
    ) -> Result<&str, cxx::Exception> {
        self.write_with(timestamp, utc, |universal, pattern| {
            locale.calendar(timestamp, universal, pattern)
        })?;
        Ok(&self.text)
    }
}

pub fn format_date(
    locale: &Text,
    timestamp: i64,
    pattern: &str,
    utc: bool,
) -> Result<String, cxx::Exception> {
    let mut column = DateColumn::new(pattern);
    column.display(locale, timestamp, utc)?;
    Ok(column.text)
}

#[cfg(test)]
mod tests {
    use super::*;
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
            if cfg!(target_pointer_width = "32") && timestamp > i32::MAX as i64 {
                continue;
            }
            column.write_with(timestamp, true, |_, _| Err(())).unwrap();
            assert_eq!(column.text, expected);
        }
    }

    #[test]
    fn score_dates_retain_the_selected_spacing_and_retry_unavailable_local_time() {
        for (pattern, expected) in [
            ("%H:%M %d.%m.%Y", "03:04 29.02.2024"),
            ("%H:%M %m/%d/%Y ", "03:04 02/29/2024 "),
            ("%Y-%m-%d %H:%M", "2024-02-29 03:04"),
            ("%D %R", "02/29/24 03:04"),
            ("%T %F", "03:04:05 2024-02-29"),
            ("%%  Date", "%  Date"),
        ] {
            let mut calls = Vec::new();
            let mut column = DateColumn::new(pattern);
            column
                .write_with(-1, false, |utc, pattern| {
                    calls.push(utc);
                    assert!(pattern.is_empty());
                    Ok::<_, ()>(if utc {
                        Calendar {
                            valid: true,
                            year: 2024,
                            month: 2,
                            day: 29,
                            hour: 3,
                            minute: 4,
                            second: 5,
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
    fn locale_directives_and_custom_formats_are_passed_through_intact() {
        for pattern in ["%c", "%X %Y-%m-%d", "%A %% %b", "%z", "{", "%"] {
            let mut column = DateColumn::new(pattern);
            column
                .write_with(0, false, |utc, native| {
                    assert!(!utc);
                    assert_eq!(native, pattern);
                    Ok::<_, ()>(Calendar {
                        valid: true,
                        localized: "samedi".into(),
                        ..Calendar::default()
                    })
                })
                .unwrap();
            assert_eq!(column.text, "samedi");
        }
    }
}
