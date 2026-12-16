//! Profile and MIDI port selection use the same device name rules.
use super::Profile;
use super::ffi::{NativePattern, compile_pattern};
use regex::bytes::{Regex, RegexBuilder};

pub(super) enum Filter {
    Absent,
    Bytes(Regex),
    Custom(cxx::UniquePtr<NativePattern>),
}

impl Filter {
    pub(super) fn new(profile: &Profile) -> Result<Self, String> {
        if !profile.has_regex {
            return Ok(Self::Absent);
        }
        Self::expression(&profile.pattern)
    }

    pub(super) fn expression(pattern: &str) -> Result<Self, String> {
        if let Some(regex) = compile(pattern) {
            return Ok(Self::Bytes(regex));
        }
        compile_pattern(pattern)
            .map(Self::Custom)
            .map_err(|e| e.to_string())
    }

    pub(super) fn matches(&self, name: &[u8]) -> Result<bool, String> {
        match self {
            Self::Absent => Ok(false),
            Self::Bytes(regex) => Ok(regex.is_match(name)),
            Self::Custom(pattern) => pattern.matches(name).map_err(|e| e.to_string()),
        }
    }
}

// Device names are raw bytes, even on Windows. Translate only constructs
// whose boolean search agrees with ECMAScript. Locale classes, lookaround,
// backreferences and unsupported syntax retain the platform matcher.
fn compile(expression: &str) -> Option<Regex> {
    use std::fmt::Write;
    let mut pattern = String::with_capacity(expression.len());
    let mut input = expression.chars();
    let mut repeatable = false;
    while let Some(c) = input.next() {
        let mut atom = true;
        match c {
            '^' | '$' | '|' => {
                atom = false;
                pattern.push(c);
            }
            '(' => {
                // Capture indices are unobservable without a backreference.
                if let Some(after) = input.as_str().strip_prefix('?') {
                    input = after.strip_prefix(':')?.chars();
                }
                pattern.push_str("(?:");
                atom = false;
            }
            '*' | '?' | '+' | '{' => {
                if !repeatable {
                    return None;
                }
                if c == '{' {
                    let (count, rest) = input.as_str().split_once('}')?;
                    let (min, max) = count.split_once(',').unwrap_or((count, ""));
                    if min.is_empty() || !min.bytes().chain(max.bytes()).all(|b| b.is_ascii_digit())
                    {
                        return None;
                    }
                    write!(pattern, "{{{count}}}").ok()?;
                    input = rest.chars();
                } else {
                    pattern.push(c);
                }
                if let Some(after) = input.as_str().strip_prefix('?') {
                    pattern.push('?');
                    input = after.chars();
                }
                atom = false;
            }
            '.' => pattern.push_str(r"[^\r\n]"),
            '\\' => match input.next()? {
                's' => pattern.push_str(r"[\x09-\x0d ]"),
                'S' => pattern.push_str(r"[^\x09-\x0d ]"),
                'x' => {
                    let hex = input.as_str().get(..2)?;
                    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return None;
                    }
                    pattern.push_str(r"\x");
                    pattern.push_str(hex);
                    input = input.as_str()[2..].chars();
                }
                c if r"dDwWnrtf\^$.|?*+()[]{}".contains(c) => {
                    pattern.push('\\');
                    pattern.push(c);
                }
                _ => return None,
            },
            '[' => {
                let (class, rest) = input.as_str().split_once(']')?;
                let body = class.strip_prefix('^').unwrap_or(class);
                if body.is_empty()
                    || body.contains("--")
                    || !body
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b" _-".contains(&b))
                {
                    return None;
                }
                write!(pattern, "[{class}]").ok()?;
                input = rest.chars();
            }
            ']' | '}' => return None,
            c if c.is_ascii() => pattern.push(c),
            // A quantifier after a multibyte character applies only to
            // the final byte, just as in the original char-based matcher.
            c => {
                for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                    write!(pattern, "\\x{byte:02x}").ok()?;
                }
            }
        }
        repeatable = atom;
    }
    RegexBuilder::new(&pattern).unicode(false).build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_name_expressions_match_the_platform_on_unconverted_bytes() {
        let names: &[&[u8]] = &[
            b"",
            b" ",
            b"Pad",
            b"Pad1",
            b"Pad1\n",
            b"Pad 42",
            b"Pad\x0b42",
            b"PAD-2",
            b"Drum Kit",
            b"Drum kit",
            b"USB MIDI (in)",
            b"Input #3",
            b"USB 100",
            b"USB 12",
            b"A\xffB",
            b"A\rB",
            b"A\nB",
            b"Pad-12",
            b"Y-32",
            b"Y-1",
            b"Y-512",
            b"Y-1234",
            b"USB_20",
            b"MIDI+",
            "Batería".as_bytes(),
            "音楽 2".as_bytes(),
            b"\xffGuitar\0Pad",
            b"\x7f",
        ];
        for expression in [
            "^Pad",
            "Pad$",
            "^Pad[0-9]?$",
            "^Pad(1| 42)$",
            "^(?:USB|Pad)[ -]?[0-9]+$",
            r"^Y-\d{1,3}$",
            r"^USB\s+\d{2}$",
            r"\w{3}_\d+",
            "^[A-Z]+-[1-5]$",
            "^A.B$",
            r"^MIDI\+$",
            r"USB MIDI \(in\)",
            "Drum [Kk]it",
            "^[^0-9]+$",
            r"Pad\s42",
            "Input #3",
            "Batería",
            "音楽 [0-9]",
            r"\x7f",
            "^(Pad|Drum).*",
        ] {
            let native = compile_pattern(expression).unwrap();
            let rust = compile(expression).unwrap_or_else(|| panic!("still native: {expression}"));
            for &name in names {
                assert_eq!(
                    rust.is_match(name),
                    native.matches(name).unwrap(),
                    "{expression} {name:?}"
                );
            }
        }
    }

    #[test]
    fn platform_specific_expressions_keep_the_original_matcher_and_errors() {
        for expression in [
            r"^Pad(?=1)",
            r"Z-([0-9])\1",
            "(?i)pad",
            "[[:alnum:]]",
            r"\u00ff",
            "[",
            "a++",
            "a**",
            "^*",
            "x{2,1}",
            r"\x4",
        ] {
            assert!(compile(expression).is_none(), "{expression}");
            assert_eq!(
                Filter::expression(expression).is_ok(),
                compile_pattern(expression).is_ok(),
                "{expression}"
            );
        }
    }
}
