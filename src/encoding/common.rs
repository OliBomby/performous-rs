//! Decoders for the common chart and theme encodings. An unrecognized
//! name or ill-formed sequence uses the platform converter.
mod pages;
pub(crate) use pages::lookup as page;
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
    let page = pages::lookup(name);
    if bytes.is_ascii() && (page.is_some() || name.eq_ignore_ascii_case("US-ASCII")) {
        return std::str::from_utf8(bytes).ok().map(Cow::Borrowed);
    }
    let page = page?;
    let mut text = String::with_capacity(bytes.len() + bytes.len() / 8);
    for &byte in bytes {
        text.push(if byte < 128 {
            char::from(byte)
        } else {
            page[usize::from(byte - 128)]
        });
    }
    Some(Cow::Owned(text))
}

fn wide(bytes: &[u8], word: impl Fn([u8; 2]) -> u16) -> Option<String> {
    let (pairs, rest) = bytes.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }

    let mut text = String::with_capacity(bytes.len());
    // Most input is BMP. Ask the standard decoder to validate surrogate pairs only.
    let mut it = pairs.iter().copied().map(word);
    while let Some(code) = it.next() {
        let c = char::from_u32(code.into()).or_else(|| {
            let pair = [code, it.next()?];
            char::decode_utf16(pair).next()?.ok()
        })?;
        text.push(c);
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
    fn legacy_song_titles_use_the_declared_alphabet() {
        for (page, bytes, expected) in [
            ("Windows-1250", &b"\xa3\xf3d\x9f"[..], "Łódź"),
            ("cp1251", b"\xcf\xe5\xf1\xed\xff", "Песня"),
            ("windows-1254", b"\xfd\xfe\xfdk", "ışık"),
            ("iso-8859-2", b"\xa3\xf3d\xbc", "Łódź"),
            ("ISO-8859-5", b"\xbf\xd5\xe1\xdd\xef", "Песня"),
            ("ISO-8859-9", b"\xfd\xfe\xfdk", "ışık"),
            ("ISO-8859-15", b"\xbc\xa4", "Œ€"),
        ] {
            assert_eq!(decode(bytes, page).as_deref(), Some(expected), "{page}");
            assert!(matches!(decode(b"la\0la", page), Some(Cow::Borrowed("la\0la"))));
        }
    }

    #[test]
    fn legacy_controls_and_embedded_nuls_follow_the_declared_page() {
        let bytes = b"Caf\xe9\x00\x80\x81\x9c";
        for name in ["windows-1252", "WINDOWS-1252", "cp1252"] {
            assert_eq!(decode(bytes, name).as_deref(), Some("Café\0€\u{81}œ"));
        }
        assert_eq!(decode(bytes, "ISO-8859-1").as_deref(), Some("Café\0\u{80}\u{81}\u{9c}"));
        assert!(decode(bytes, "UTF-8").is_none());
        assert!(decode(b"abc", "unknown-encoding").is_none());
    }

    #[test]
    fn preserve_signatures_and_surrogate_pairs_until_the_caller_strips_the_bom() {
        let text = "\u{feff}Ēcho\0音\u{1d11e}";
        let little = text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let big = text.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<_>>();
        for (name, bytes) in [("UTF-8", text.as_bytes()), ("UTF-16LE", &little), ("UTF-16BE", &big)] {
            assert_eq!(decode(bytes, name).as_deref(), Some(text));
        }
        assert!(decode(b"\0a\0", "UTF-16BE").is_none());
        assert!(decode(b"\0\xd8", "UTF-16LE").is_none());
    }
}

#[test]
fn rejects_broken_surrogate_pairs_even_after_valid_supplementary_characters() {
    for units in [[0xd800u16, 0xdc00, 0xd800, 65], [0xd800, 0xdc00, 0xdc00, 0xd800]] {
        let bytes = units.into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert!(wide(&bytes, u16::from_le_bytes).is_none());
    }
}
