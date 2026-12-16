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
    fn render(self, pattern: &str) -> String {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
            ..
        } = self;
        let mut out = String::with_capacity(pattern.len() + 8);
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
        out
    }
}

fn format<E>(
    pattern: &str,
    utc: bool,
    mut calendar: impl FnMut(bool, &str) -> Result<Calendar, E>,
) -> Result<String, E> {
    let numeric = numeric(pattern);
    let native = if numeric { "" } else { pattern };
    let mut fields = calendar(utc, native)?;
    if !utc && !fields.valid {
        fields = calendar(true, native)?;
    }
    Ok(if numeric {
        fields.render(pattern)
    } else {
        fields.localized
    })
}

pub fn format_date(
    locale: &Text,
    timestamp: i64,
    pattern: &str,
    utc: bool,
) -> Result<String, cxx::Exception> {
    format(pattern, utc, |universal, pattern| {
        locale.calendar(timestamp, universal, pattern)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
            let text = format(pattern, false, |utc, pattern| {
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
            assert_eq!(text, expected);
        }
    }

    #[test]
    fn locale_directives_and_custom_formats_are_passed_through_intact() {
        for pattern in ["%c", "%X %Y-%m-%d", "%A %% %b", "%z", "{", "%"] {
            let label = format(pattern, false, |utc, native| {
                assert!(!utc);
                assert_eq!(native, pattern);
                Ok::<_, ()>(Calendar {
                    valid: true,
                    localized: "samedi".into(),
                    ..Calendar::default()
                })
            })
            .unwrap();
            assert_eq!(label, "samedi");
        }
    }
}
