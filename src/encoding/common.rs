//! Decoders for the common chart and theme encodings. An unrecognized
//! name or ill-formed sequence uses the platform converter.
use std::borrow::Cow;

pub(super) fn decode<'a>(bytes: &'a [u8], name: &str) -> Option<Cow<'a, str>> {
    if name.eq_ignore_ascii_case("UTF-8") {
        return std::str::from_utf8(bytes).ok().map(Cow::Borrowed);
    }
    if name.eq_ignore_ascii_case("UTF-16LE") {
        return wide(bytes, u16::from_le_bytes).map(Cow::Owned);
    }
    if name.eq_ignore_ascii_case("UTF-16BE") {
        return wide(bytes, u16::from_be_bytes).map(Cow::Owned);
    }
    let windows = name.eq_ignore_ascii_case("windows-1252") || name.eq_ignore_ascii_case("cp1252");
    let single = windows || name.eq_ignore_ascii_case("ISO-8859-1");
    if bytes.is_ascii() && (single || name.eq_ignore_ascii_case("US-ASCII")) {
        return std::str::from_utf8(bytes).ok().map(Cow::Borrowed);
    }
    single.then(|| Cow::Owned(single_byte(bytes, windows)))
}

fn single_byte(bytes: &[u8], windows: bool) -> String {
    // The five unassigned Windows slots retain their C1 control values.
    const C1: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    let mut text = String::with_capacity(bytes.len() + bytes.len() / 8);
    for &byte in bytes {
        let c = if windows && (0x80..0xa0).contains(&byte) {
            C1[usize::from(byte - 0x80)]
        } else {
            char::from(byte)
        };
        text.push(c);
    }
    text
}

fn wide(bytes: &[u8], word: impl Fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let mut text = String::with_capacity(bytes.len());
    for (index, &pair) in pairs.iter().enumerate() {
        let code = u32::from(word(pair));
        if let Some(ch) = char::from_u32(code) {
            text.push(ch);
        } else {
            // Continue with surrogate-aware decoding at the first pair.
            for c in char::decode_utf16(pairs[index..].iter().copied().map(word)) {
                text.push(c.ok()?);
            }
            break;
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_in_single_byte_charts_needs_no_copy() {
        for name in ["windows-1252", "cp1252", "ISO-8859-1", "US-ASCII", "UTF-8"] {
            assert!(matches!(decode(b"la", name), Some(Cow::Borrowed("la"))));
        }
        assert_eq!(decode(b"l\0a\0", "UTF-16LE").as_deref(), Some("la"));
        assert!(decode(b"\x80", "US-ASCII").is_none());
    }

    #[test]
    fn legacy_controls_and_embedded_nuls_follow_the_declared_page() {
        let bytes = b"Caf\xe9\x00\x80\x81\x9c";
        for name in ["windows-1252", "WINDOWS-1252", "cp1252"] {
            assert_eq!(decode(bytes, name).as_deref(), Some("Café\0€\u{81}œ"));
        }
        assert_eq!(
            decode(bytes, "ISO-8859-1").as_deref(),
            Some("Café\0\u{80}\u{81}\u{9c}")
        );
        assert!(decode(bytes, "UTF-8").is_none());
        assert!(decode(b"abc", "unknown-encoding").is_none());
    }

    #[test]
    fn preserve_signatures_and_surrogate_pairs_until_the_caller_strips_the_bom() {
        let text = "\u{feff}Ēcho\0音\u{1d11e}";
        let little = text
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        let big = text
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        for (name, bytes) in [
            ("UTF-8", text.as_bytes()),
            ("UTF-16LE", &little),
            ("UTF-16BE", &big),
        ] {
            assert_eq!(decode(bytes, name).as_deref(), Some(text));
        }
        assert!(decode(b"\0a\0", "UTF-16BE").is_none());
        assert!(decode(b"\0\xd8", "UTF-16LE").is_none());
    }
}
