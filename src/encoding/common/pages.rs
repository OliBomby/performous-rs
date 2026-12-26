//! Cache the common single-byte converters for chart decoding and reverse
//! translation. Fall back to the full converter if a page is unavailable.
use std::sync::OnceLock;
type Page = [char; 128];

fn page(index: usize, name: &str) -> Option<&'static Page> {
    static PAGES: [OnceLock<Option<Page>>; 9] = [const { OnceLock::new() }; 9];
    PAGES[index]
        .get_or_init(|| {
            let bytes: [u8; 128] = std::array::from_fn(|i| i as u8 + 128);
            let text = super::super::icu::legacy(&bytes, name).ok()?;
            let units: [u16; 128] = text.try_into().ok()?;
            let mut page = ['\0'; 128];
            for (ch, unit) in page.iter_mut().zip(units) {
                *ch = char::from_u32(unit.into())?;
            }
            Some(page)
        })
        .as_ref()
}

pub(crate) fn lookup(name: &str) -> Option<&'static Page> {
    let name = name.as_bytes();
    if let Some((prefix, number)) = name.split_last_chunk::<4>()
        && (prefix.eq_ignore_ascii_case(b"windows-") || prefix.eq_ignore_ascii_case(b"cp"))
    {
        return match number {
            b"1250" => page(0, "windows-1250"),
            b"1251" => page(1, "windows-1251"),
            b"1252" => page(2, "windows-1252"),
            b"1254" => page(3, "windows-1254"),
            _ => None,
        };
    }
    let (prefix, number) = name.split_first_chunk::<9>()?;
    if !prefix.eq_ignore_ascii_case(b"ISO-8859-") {
        return None;
    }
    match number {
        b"1" => page(4, "ISO-8859-1"),
        b"2" => page(5, "ISO-8859-2"),
        b"5" => page(6, "ISO-8859-5"),
        b"9" => page(7, "ISO-8859-9"),
        b"15" => page(8, "ISO-8859-15"),
        _ => None,
    }
}

#[test]
fn all_cached_mappings_agree_with_the_platform_converter() {
    let bytes: Vec<_> = (0..=255).collect();
    for charset in [
        "windows-1250",
        "windows-1251",
        "windows-1252",
        "windows-1254",
        "ISO-8859-1",
        "ISO-8859-2",
        "ISO-8859-5",
        "ISO-8859-9",
        "ISO-8859-15",
    ] {
        let expected = super::super::icu::legacy(&bytes, charset).unwrap();
        let actual = super::decode(&bytes, charset).unwrap();
        assert_eq!(actual.encode_utf16().collect::<Vec<_>>(), expected, "{charset}");
    }
}
