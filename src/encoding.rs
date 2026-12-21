//! Encoding policy for song files, catalog keys and device labels.
//! Keep raw bytes intact on the UTF-8 fast path, including malformed input.
//! The chart parser validates the result when it needs a Rust string.
use crate::logging::{
    ffi::{Level, System},
    record,
};
mod catalog;
mod common;
mod detector;
pub(crate) use common::page;
mod sort;
use ffi::Mapping;
pub(crate) use sort::{Keys, sort_keys};
use std::borrow::Cow;
#[cfg(performous_desktop)]
mod icu;

#[allow(unsafe_code)]
#[cfg_attr(not(performous_bridge), performous_shared_types::data)]
#[cxx::bridge(namespace = "encoding")]
pub mod ffi {
    #[derive(PartialEq, Eq)]
    enum Mapping {
        Keep,
        Lower,
        Upper,
        Title,
    }
    // SAFETY: The locale and its compiled expression are owned by one
    // thread. Native operations retain no references to the buffers.
    #[cfg(feature = "native-tests")]
    unsafe extern "C++" {
        include!("articleexpression.hh");
        type SortLocale;
        fn sort_locale() -> Result<UniquePtr<SortLocale>>;
        fn current(self: &SortLocale) -> bool;
        fn alphabet(
            self: &SortLocale,
            lower: &mut [u8; 256],
            space: &mut [bool; 256],
        ) -> Result<()>;
        fn compile(self: Pin<&mut SortLocale>, pattern: &str) -> Result<()>;
        fn replace(self: &SortLocale, value: &[u8], format: &str) -> Result<Vec<u8>>;
    }

    // SAFETY: scripted failure fixtures take ownership of their UTF-16 data.
    #[cfg(feature = "native-tests")]
    unsafe extern "C++" {
        include!("encodinghost.hh");
        type Search;
        fn set_term(self: Pin<&mut Search>, text: Vec<u16>) -> Result<()>;
        fn matches(self: Pin<&mut Search>, text: Vec<u16>) -> Result<bool>;
    }
    #[cfg(feature = "native-tests")]
    impl UniquePtr<Search> {}

    #[cfg(any(feature = "native-tests", all(windows, not(target_env = "gnu"))))]
    extern "Rust" {
        fn owned_bytes(text: &CxxString) -> Vec<u8>;
    }

    #[cfg(feature = "native-tests")]
    extern "Rust" {
        type Matcher;
        fn test_query(query: &str) -> Result<Box<Matcher>>;
        fn matches(self: &mut Matcher, text: &[u8]) -> Result<bool>;
        fn wide(bytes: &[u8]) -> Vec<u16>;
        fn transcode(bytes: &[u8], name: &str) -> Result<String>;
        fn converted_bytes(bytes: &[u8]) -> Result<Vec<u8>>;
        fn map_case(bytes: &[u8], mapping: Mapping) -> Result<String>;
        fn case_equal(left: &[u8], right: &[u8], assume_utf8: bool) -> Result<bool>;
        fn right_to_left(bytes: &[u8]) -> Result<bool>;
    }
}

// Native translations and Windows narrow paths need not be UTF-8.
#[cfg(any(
    all(test, performous_bridge),
    feature = "native-tests",
    all(windows, not(target_env = "gnu"))
))]
fn owned_bytes(text: &cxx::CxxString) -> Vec<u8> {
    text.as_bytes().to_vec()
}

const BOM: &[u8] = b"\xef\xbb\xbf";

fn sample(bytes: &[u8]) -> &[u8] {
    if bytes.len() > 256 {
        &bytes[..255]
    } else {
        bytes
    }
}

fn uncertain(bytes: &[u8], charset: &str) -> Vec<u8> {
    let mut msg = format!("Detected encoding={charset}, for text sample='").into_bytes();
    msg.extend_from_slice(sample(bytes));
    msg.extend_from_slice(b"' not reliable.");
    msg
}

fn detect(
    bytes: &[u8],
    guess: impl FnOnce(&[u8]) -> (&'static str, bool),
) -> (&[u8], &'static str) {
    if let Some(text) = bytes.strip_prefix(BOM) {
        return (text, "UTF-8");
    }
    let (charset, reliable) = guess(bytes);
    if !reliable {
        record(System::I18N, Level::Info, &uncertain(bytes, charset));
    }
    (bytes, charset)
}

fn source(bytes: &[u8]) -> (&[u8], &'static str) {
    detect(bytes, detector::detect)
}

// ICU returns the required length, excluding any optional terminator.
// Expansion (for example ﬃ -> FFI) must retry the entire operation.
#[cfg(performous_desktop)]
fn fill<E>(
    size: usize,
    mut write: impl FnMut(&mut [u16]) -> Result<usize, E>,
) -> Result<Vec<u16>, E> {
    let mut output = vec![0; size.max(1)];
    loop {
        let written = write(&mut output)?;
        if written <= output.len() {
            output.truncate(written);
            return Ok(output);
        }
        output.resize(written, 0);
    }
}

fn wide(bytes: &[u8]) -> Vec<u16> {
    String::from_utf8_lossy(bytes).encode_utf16().collect()
}

fn legacy(bytes: &[u8], charset: &str) -> Result<Vec<u16>, String> {
    #[cfg(performous_desktop)]
    return icu::legacy(bytes, charset);
    #[cfg(not(performous_desktop))]
    {
        let _ = (bytes, charset);
        Err("Missing desktop codecs".into())
    }
}

fn unicode(bytes: &[u8], charset: &str) -> Result<Vec<u16>, String> {
    if charset == "UTF-8" {
        Ok(wide(bytes))
    } else {
        legacy(bytes, charset)
    }
}

pub(crate) fn transcode(bytes: &[u8], name: &str) -> Result<String, String> {
    read_as(bytes, name).map(Cow::into_owned)
}

pub(crate) fn read_as<'a>(bytes: &'a [u8], name: &str) -> Result<Cow<'a, str>, String> {
    if let Some(text) = common::decode(bytes, name) {
        return Ok(text);
    }
    Ok(Cow::Owned(String::from_utf16_lossy(&legacy(bytes, name)?)))
}

fn log_charset(filename: &[u8], charset: &str) {
    if !filename.is_empty() {
        let mut msg = b"Filename=".to_vec();
        msg.extend_from_slice(filename);
        msg.extend_from_slice(
            format!(" does not seem to be UTF-8. Detected encoding={charset}").as_bytes(),
        );
        record(System::I18N, Level::Info, &msg);
    }
}

/// A borrowed result is the input itself or its suffix after the signature.
/// Only legacy encodings need a separate UTF-8 allocation.
pub(crate) fn decode<'a>(bytes: &'a [u8], filename: &[u8]) -> Result<Cow<'a, str>, String> {
    let (text, charset) = source(bytes);
    if charset == "UTF-8" {
        return std::str::from_utf8(text).map(Cow::Borrowed).map_err(|_| {
            if filename.is_empty() {
                "data for rust::String is not utf-8".into()
            } else {
                "Does not look like a song file (binary)".into()
            }
        });
    }
    log_charset(filename, charset);
    mapped_text(text, charset, Mapping::Keep)
}

/// One iterator per filter operation. A scripted browser can supply a
/// failure fixture instead of searching with the live locale.
pub(crate) enum Matcher {
    Live(crate::collation::Search),
    #[cfg(feature = "native-tests")]
    Scripted(cxx::UniquePtr<ffi::Search>),
}

#[cfg(feature = "native-tests")]
fn test_query(query: &str) -> Result<Box<Matcher>, String> {
    Matcher::live(query).map(Box::new)
}

impl Matcher {
    pub(crate) fn new(_locale: &crate::catalog::ffi::Text, query: &str) -> Result<Self, String> {
        #[cfg(feature = "native-tests")]
        {
            let mut search = _locale.matcher().map_err(|e| e.to_string())?;
            if let Some(engine) = search.as_mut() {
                let term = decode(query.as_bytes(), &[])?;
                engine
                    .set_term(term.encode_utf16().collect())
                    .map_err(|error| error.to_string())?;
                return Ok(Self::Scripted(search));
            }
        }
        Self::live(query)
    }

    fn live(query: &str) -> Result<Self, String> {
        let term = decode(query.as_bytes(), &[])?;
        crate::collation::Search::new(term.encode_utf16().collect()).map(Self::Live)
    }

    pub(crate) fn matches(&mut self, text: &[u8]) -> Result<bool, String> {
        match self {
            Self::Live(search) => search.matches(wide(text)),
            #[cfg(feature = "native-tests")]
            Self::Scripted(search) => search
                .pin_mut()
                .matches(wide(text))
                .map_err(|e| e.to_string()),
        }
    }
}

// Sort keys are byte strings and preserve the original bytes following
// a UTF-8 signature, including embedded NULs and invalid sequences.
fn decode_bytes<'a>(bytes: &'a [u8]) -> Result<Cow<'a, [u8]>, String> {
    let (text, charset) = source(bytes);
    if charset == "UTF-8" {
        return Ok(Cow::Borrowed(text));
    }
    Ok(match mapped_text(text, charset, Mapping::Keep)? {
        Cow::Borrowed(s) => Cow::Borrowed(s.as_bytes()),
        Cow::Owned(s) => Cow::Owned(s.into_bytes()),
    })
}

#[cfg(feature = "native-tests")]
fn converted_bytes(bytes: &[u8]) -> Result<Vec<u8>, String> {
    decode_bytes(bytes).map(Cow::into_owned)
}

fn mapped_text<'a>(
    text: &'a [u8],
    charset: &str,
    mapping: Mapping,
) -> Result<Cow<'a, str>, String> {
    let mut mapped = if mapping == Mapping::Keep {
        if charset == "UTF-8" {
            String::from_utf8_lossy(text)
        } else {
            read_as(text, charset)?
        }
    } else {
        #[cfg(performous_desktop)]
        {
            let input = unicode(text, charset)?;
            let result = icu::map(&input, mapping, &crate::settings::icu_locale())?;
            Cow::Owned(String::from_utf16_lossy(&result))
        }
        #[cfg(not(performous_desktop))]
        return Err("Missing desktop codecs".into());
    };
    // A legacy decoder may emit its own leading signature.
    if mapped.as_bytes().starts_with(BOM) {
        mapped.to_mut().drain(..BOM.len());
    }
    Ok(mapped)
}

pub(crate) fn map_case(bytes: &[u8], mapping: Mapping) -> Result<String, String> {
    let (text, charset) = source(bytes);
    mapped_text(text, charset, mapping).map(Cow::into_owned)
}

pub(crate) fn case_equal(left: &[u8], right: &[u8], assume_utf8: bool) -> Result<bool, String> {
    if left == right {
        return Ok(true);
    }
    let ((a, ac), (b, bc)) = if assume_utf8 {
        (
            (catalog::field(left), "UTF-8"),
            (catalog::field(right), "UTF-8"),
        )
    } else {
        (source(left), source(right))
    };
    let left = unicode(a, ac)?;
    let right = unicode(b, bc)?;
    #[cfg(performous_desktop)]
    return icu::folded_equal(&left, &right);
    #[cfg(not(performous_desktop))]
    {
        let _ = (left, right);
        Err("Missing desktop codecs".into())
    }
}

#[cfg(feature = "native-tests")]
fn right_to_left(bytes: &[u8]) -> Result<bool, String> {
    let (text, charset) = source(bytes);
    #[cfg(performous_desktop)]
    let result = icu::paragraph(&legacy(text, charset)?)?;
    #[cfg(not(performous_desktop))]
    let result = {
        let _ = charset;
        Err::<Paragraph, _>("Missing desktop codecs")?
    };
    Ok(paragraph_rtl(text, result, |message| {
        record(System::I18N, Level::Warning, message)
    }))
}

#[cfg(any(test, feature = "native-tests"))]
struct Paragraph {
    direction: i32,
    error: i32,
    name: String,
}

#[cfg(any(test, feature = "native-tests"))]
fn paragraph_rtl(text: &[u8], result: Paragraph, warn: impl FnOnce(&[u8])) -> bool {
    if result.error == 0 {
        // Performous treats mixed paragraphs like right-to-left text.
        return result.direction != 0;
    }
    let mut message = b"Error determining text direction. Will assume LTR. Text='".to_vec();
    message.extend_from_slice(text);
    message.extend_from_slice(format!("', error={}: {}", result.error, result.name).as_bytes());
    warn(&message);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(performous_bridge)]
    fn owned_bytes_preserve_embedded_nuls_and_native_encoding() {
        cxx::let_cxx_string!(value = b"A\x00\xffz");
        assert_eq!(owned_bytes(&value), b"A\x00\xffz");
    }

    #[test]
    fn direction_failure_reports_the_original_bytes_and_assumes_ltr() {
        let failure = Paragraph {
            direction: 1,
            error: 1,
            name: "U_ILLEGAL_ARGUMENT_ERROR".into(),
        };
        let mut warning = Vec::new();
        assert!(!paragraph_rtl(b"a\0\xff", failure, |msg| warning.extend_from_slice(msg)));
        assert_eq!(warning, b"Error determining text direction. Will assume LTR. Text='a\0\xff', error=1: U_ILLEGAL_ARGUMENT_ERROR");
    }

    #[test]
    fn only_a_complete_initial_signature_bypasses_detection() {
        let (bytes, charset) = detect(b"\xef\xbb\xbf\xef\xbb\xbf\x80", |_| {
            panic!("unexpected detection")
        });
        assert_eq!(bytes, b"\xef\xbb\xbf\x80");
        assert_eq!(charset, "UTF-8");
        for raw in [b"\xef\xbb".as_slice(), b"x\xef\xbb\xbf", b""] {
            let (bytes, charset) = detect(raw, |s| {
                assert_eq!(s, raw);
                ("windows-1252", true)
            });
            assert_eq!(bytes, raw);
            assert_eq!(charset, "windows-1252");
        }
    }

    #[test]
    fn detector_diagnostic_keeps_raw_bytes_and_original_cutoff() {
        let data = [0xff; 257];
        assert_eq!(sample(&data[..256]), &data[..256]);
        assert_eq!(sample(&data), &data[..255]);
    }
}
