//! High halves of the single-byte chart encodings. Each row begins
//! at a multiple of 16. The native test checks all 256 bytes against ICU,
//! including the Windows slots that preserve their C1 control values.
type Page = [char; 128];

const LATIN1: Page = {
    let mut page = ['\0'; 128];
    let mut i = 0;
    while i < page.len() {
        page[i] = (i as u8 + 128) as char;
        i += 1;
    }
    page
};

const fn replace(mut page: Page, start: usize, chars: &[char]) -> Page {
    let mut i = 0;
    while i < chars.len() {
        page[start + i - 128] = chars[i];
        i += 1;
    }
    page
}

#[rustfmt::skip]
const WESTERN: Page = replace(LATIN1, 0x80, &[
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
]);

#[rustfmt::skip]
const TURKISH: Page = replace(LATIN5, 0x80, &[
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', '\u{8e}', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', '\u{9e}', 'Ÿ',
]);

#[rustfmt::skip]
const LATIN2: Page = replace(LATIN1, 0xa0, &[
    '\u{a0}', 'Ą', '˘', 'Ł', '¤', 'Ľ', 'Ś', '§', '¨', 'Š', 'Ş', 'Ť', 'Ź', '\u{ad}', 'Ž', 'Ż',
    '°', 'ą', '˛', 'ł', '´', 'ľ', 'ś', 'ˇ', '¸', 'š', 'ş', 'ť', 'ź', '˝', 'ž', 'ż',
    'Ŕ', 'Á', 'Â', 'Ă', 'Ä', 'Ĺ', 'Ć', 'Ç', 'Č', 'É', 'Ę', 'Ë', 'Ě', 'Í', 'Î', 'Ď',
    'Đ', 'Ń', 'Ň', 'Ó', 'Ô', 'Ő', 'Ö', '×', 'Ř', 'Ů', 'Ú', 'Ű', 'Ü', 'Ý', 'Ţ', 'ß',
    'ŕ', 'á', 'â', 'ă', 'ä', 'ĺ', 'ć', 'ç', 'č', 'é', 'ę', 'ë', 'ě', 'í', 'î', 'ď',
    'đ', 'ń', 'ň', 'ó', 'ô', 'ő', 'ö', '÷', 'ř', 'ů', 'ú', 'ű', 'ü', 'ý', 'ţ', '˙',
]);

#[rustfmt::skip]
const CENTRAL: Page = replace(LATIN2, 0x80, &[
    '€', '\u{81}', '‚', '\u{83}', '„', '…', '†', '‡', '\u{88}', '‰', 'Š', '‹', 'Ś', 'Ť', 'Ž', 'Ź',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '\u{98}', '™', 'š', '›', 'ś', 'ť', 'ž', 'ź',
    '\u{a0}', 'ˇ', '˘', 'Ł', '¤', 'Ą', '¦', '§', '¨', '©', 'Ş', '«', '¬', '\u{ad}', '®', 'Ż',
    '°', '±', '˛', 'ł', '´', 'µ', '¶', '·', '¸', 'ą', 'ş', '»', 'Ľ', '˝', 'ľ', 'ż',
]);

#[rustfmt::skip]
const CYRILLIC: Page = replace(LATIN1, 0x80, &[
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ',
    'ђ', '‘', '’', '“', '”', '•', '–', '—', '\u{98}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ',
    '\u{a0}', 'Ў', 'ў', 'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{ad}', '®', 'Ї',
    '°', '±', 'І', 'і', 'ґ', 'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
    'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П',
    'Р', 'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я',
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п',
    'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
]);

#[rustfmt::skip]
const ISO_CYRILLIC: Page = replace(LATIN1, 0xa0, &[
    '\u{a0}', 'Ё', 'Ђ', 'Ѓ', 'Є', 'Ѕ', 'І', 'Ї', 'Ј', 'Љ', 'Њ', 'Ћ', 'Ќ', '\u{ad}', 'Ў', 'Џ',
    'А', 'Б', 'В', 'Г', 'Д', 'Е', 'Ж', 'З', 'И', 'Й', 'К', 'Л', 'М', 'Н', 'О', 'П',
    'Р', 'С', 'Т', 'У', 'Ф', 'Х', 'Ц', 'Ч', 'Ш', 'Щ', 'Ъ', 'Ы', 'Ь', 'Э', 'Ю', 'Я',
    'а', 'б', 'в', 'г', 'д', 'е', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п',
    'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
    '№', 'ё', 'ђ', 'ѓ', 'є', 'ѕ', 'і', 'ї', 'ј', 'љ', 'њ', 'ћ', 'ќ', '§', 'ў', 'џ',
]);

const LATIN5: Page = {
    let mut page = LATIN1;
    page[0xd0 - 128] = 'Ğ';
    page[0xdd - 128] = 'İ';
    page[0xde - 128] = 'Ş';
    page[0xf0 - 128] = 'ğ';
    page[0xfd - 128] = 'ı';
    page[0xfe - 128] = 'ş';
    page
};

const LATIN9: Page = {
    let mut page = LATIN1;
    page[0xa4 - 128] = '€';
    page[0xa6 - 128] = 'Š';
    page[0xa8 - 128] = 'š';
    page[0xb4 - 128] = 'Ž';
    page[0xb8 - 128] = 'ž';
    page[0xbc - 128] = 'Œ';
    page[0xbd - 128] = 'œ';
    page[0xbe - 128] = 'Ÿ';
    page
};

pub(crate) fn lookup(name: &str) -> Option<&'static Page> {
    let name = name.as_bytes();
    if let Some((prefix, number)) = name.split_last_chunk::<4>()
        && (prefix.eq_ignore_ascii_case(b"windows-") || prefix.eq_ignore_ascii_case(b"cp"))
    {
        return match number {
            b"1250" => Some(&CENTRAL),
            b"1251" => Some(&CYRILLIC),
            b"1252" => Some(&WESTERN),
            b"1254" => Some(&TURKISH),
            _ => None,
        };
    }
    let (prefix, number) = name.split_first_chunk::<9>()?;
    if !prefix.eq_ignore_ascii_case(b"ISO-8859-") {
        return None;
    }
    match number {
        b"1" => Some(&LATIN1),
        b"2" => Some(&LATIN2),
        b"5" => Some(&ISO_CYRILLIC),
        b"9" => Some(&LATIN5),
        b"15" => Some(&LATIN9),
        _ => None,
    }
}
