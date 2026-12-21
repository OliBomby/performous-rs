//! Read through a bounded stream even if a chart grows while being scanned.
use super::{is_ini, types::Format};
use crate::library::path;
use std::fs::File;
use std::io::Read;

pub(crate) const OPEN_ERROR: &str = "Could not open song file";

pub fn read_chart(filename: &[u8]) -> Result<Vec<u8>, &'static str> {
    const SIZE: &str = "Does not look like a song file (wrong size)";
    const MAX: u64 = 100_000;
    let name = path(filename).map_err(|_| OPEN_ERROR)?;
    // A named pipe with a .txt suffix must not stall the scanner.
    if !name.is_file() {
        return Err(OPEN_ERROR);
    }
    let file = File::open(name).map_err(|_| OPEN_ERROR)?;
    let len = file.metadata().map_err(|_| OPEN_ERROR)?.len();
    if len > MAX {
        return Err(SIZE);
    }
    let mut bytes = Vec::with_capacity(len as usize + 1);
    file.take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| OPEN_ERROR)?;
    if !(10..=MAX as usize).contains(&bytes.len()) {
        return Err(SIZE);
    }
    Ok(bytes)
}

// Encoding conversion has already checked complete UTF-8 code points,
// even if the byte limit lands in the middle of a character.
fn text_prefix(text: &str, limit: usize) -> bool {
    text.bytes()
        .take(limit)
        .all(|b| b >= 32 || matches!(b, b'\t'..=b'\r'))
}

pub fn format(raw: &[u8], text: &str) -> Result<Format, &'static str> {
    if !text_prefix(text, 32) {
        return Err("Does not look like a song file (binary)");
    }
    if raw.starts_with(b"<?") {
        return Ok(Format::Xml);
    }
    if matches!(text.as_bytes(), [b'#', b'A'..=b'Z', ..]) {
        // A semicolon before the first newline takes precedence over TXT.
        return Ok(
            if text.split('\n').next().is_some_and(|s| s.contains(';')) {
                Format::Sm
            } else {
                Format::Txt
            },
        );
    }
    if is_ini(text) {
        return Ok(Format::Ini);
    }
    Err("Does not look like a song file (wrong header)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_prefix_allows_whitespace_bom_and_complete_utf8_code_points() {
        for text in [
            "text",
            "\u{feff}text",
            "first\nsecond",
            "first\rsecond",
            "first\tsecond",
            "German auml: ä",
            "euro sign: €",
            "\u{12120}",
            "\u{10348}",
            "4 byte utf-8: \u{10348}",
            "4 byte utf-8 \u{10348} inside ascii",
        ] {
            assert!(text_prefix(text, 32));
        }
        for limit in [12, 13] {
            assert!(text_prefix("euro sign: €", limit));
        }
        assert!(!text_prefix(&format!("{}\0", "a".repeat(31)), 32));
        assert!(text_prefix(&format!("{}\0", "a".repeat(32)), 32));
    }

    #[test]
    fn malformed_utf8_and_binary_prefixes_are_rejected() {
        for bytes in [
            &b"text\x01\x02\x03other"[..],
            b"\0\0\0\0",
            b"\xff\xff\xff\xff",
            b"\x01\x02\x03",
            b"euro sign: \xe2\x82\xac\xac\xac",
            b"\xef\xbb\xbftext\0other",
        ] {
            assert!(!std::str::from_utf8(bytes).is_ok_and(|text| text_prefix(text, 32)));
        }
    }

    #[test]
    fn chart_keys_are_ascii_and_trimming_preserves_spaces_within_values() {
        for (key, lower, upper) in [
            ("", "", ""),
            ("lower", "lower", "LOWER"),
            ("UPPER", "upper", "UPPER"),
            ("MiXed", "mixed", "MIXED"),
            ("0123", "0123", "0123"),
            ("äöüÄÖÜ", "äöüÄÖÜ", "äöüÄÖÜ"),
        ] {
            assert_eq!(key.to_ascii_lowercase(), lower);
            assert_eq!(key.to_ascii_uppercase(), upper);
        }
        for padding in ["", " ", "  ", " \n\r\t"] {
            assert!(padding.trim_ascii().is_empty());
            for text in [
                format!("{padding}X"),
                format!("X{padding}"),
                format!("{padding}X{padding}"),
            ] {
                assert_eq!(text.trim_ascii(), "X");
            }
            let value = format!("X{padding}Y");
            assert_eq!(format!("{padding}{value}{padding}").trim_ascii(), value);
        }
        let fields = crate::charts::ini_fields("[SoNg]\n  NaME = X  Y \t\nArTiSt = äÖÜ\n", &mut 0);
        assert_eq!(fields[0].key, "name");
        assert_eq!(fields[0].value, "X  Y");
        assert_eq!(fields[1].key, "artist");
        assert_eq!(fields[1].value, "äÖÜ");
        assert_eq!(fields.iter().map(|f| f.line).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(
            fields.iter().rev().map(|f| f.line).collect::<Vec<_>>(),
            [3, 2]
        );
        let fields = crate::charts::ini_fields("empty=\nname=a<br>b", &mut 0);
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].value, "a\nb");
    }
}
