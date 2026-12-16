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
use cxx::UniquePtr;
use ffi::{Codecs, Mapping};
pub(crate) use sort::{Keys, sort_keys};
use std::rc::Rc;
use std::{borrow::Cow, cell::RefCell, collections::HashMap};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "encoding")]
pub mod ffi {
    #[derive(PartialEq, Eq)]
    enum Mapping {
        Keep,
        Lower,
        Upper,
        Title,
    }
    struct Paragraph {
        direction: i32,
        error: i32,
        name: String,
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

    // SAFETY: Each converter belongs to the calling thread. The stateless host
    // borrows its handle only until the current operation returns.
    // ICU consumes the byte ranges synchronously and never retains them.
    unsafe extern "C++" {
        include!("encodinghost.hh");
        type Search;
        fn codecs(self: &Search) -> &Codecs;
        fn set_term(self: Pin<&mut Search>, text: Vec<u16>) -> Result<()>;
        fn matches(self: Pin<&mut Search>, text: Vec<u16>) -> Result<bool>;
        type Codecs;
        type Converter;
        fn open(self: &Codecs, name: &str) -> Result<UniquePtr<Converter>>;
        fn convert(
            self: &Codecs,
            text: &[u8],
            decoder: &Converter,
            dest: &mut [u16],
        ) -> Result<usize>;
        fn map(
            self: &Codecs,
            text: &[u16],
            dest: &mut [u16],
            mapping: Mapping,
            locale: &str,
        ) -> Result<usize>;
        fn folded_equal(self: &Codecs, left: &[u16], right: &[u16]) -> Result<bool>;
        #[cfg(feature = "native-tests")]
        fn paragraph(self: &Codecs, text: &[u16]) -> Result<Paragraph>;
    }
    impl UniquePtr<Search> {}

    extern "Rust" {
        fn owned_bytes(text: &CxxString) -> Vec<u8>;
    }

    #[cfg(feature = "native-tests")]
    extern "Rust" {
        fn wide(bytes: &[u8]) -> Vec<u16>;
        fn transcode(host: &Codecs, bytes: &[u8], name: &str) -> Result<String>;
        fn converted_bytes(host: &Codecs, bytes: &[u8]) -> Result<Vec<u8>>;
        fn map_case(host: &Codecs, bytes: &[u8], mapping: Mapping) -> Result<String>;
        fn case_equal(host: &Codecs, left: &[u8], right: &[u8], assume_utf8: bool) -> Result<bool>;
        fn right_to_left(host: &Codecs, bytes: &[u8]) -> Result<bool>;
    }
}

// Native translations and Windows narrow paths need not be UTF-8.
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

// Keep the converter alive outside the thread-local cache borrow.
type CachedConverter = Rc<UniquePtr<ffi::Converter>>;

// ICU converters carry state. Give the scanner, UI and other readers
// independent caches. An invalid charset must not poison a later open.
fn converter(host: &Codecs, name: &str) -> Result<CachedConverter, cxx::Exception> {
    thread_local! {
        static CACHE: RefCell<HashMap<String, CachedConverter>> = RefCell::default();
    }
    CACHE.with_borrow_mut(|cache| {
        if let Some(decoder) = cache.get(name) {
            return Ok(decoder.clone());
        }
        let decoder = Rc::new(host.open(name)?);
        cache.insert(name.to_owned(), decoder.clone());
        Ok(decoder)
    })
}

// ICU returns the required length, excluding any optional terminator.
// Expansion (for example ﬃ -> FFI) must retry the entire operation.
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

fn legacy(host: &Codecs, bytes: &[u8], charset: &str) -> Result<Vec<u16>, cxx::Exception> {
    let source = converter(host, charset)?;
    fill(bytes.len(), |dest| host.convert(bytes, &source, dest))
}

fn unicode(host: &Codecs, bytes: &[u8], charset: &str) -> Result<Vec<u16>, cxx::Exception> {
    if charset == "UTF-8" {
        Ok(wide(bytes))
    } else {
        legacy(host, bytes, charset)
    }
}

pub(crate) fn transcode(host: &Codecs, bytes: &[u8], name: &str) -> Result<String, cxx::Exception> {
    read_as(host, bytes, name).map(Cow::into_owned)
}

pub(crate) fn read_as<'a>(
    host: &Codecs,
    bytes: &'a [u8],
    name: &str,
) -> Result<Cow<'a, str>, cxx::Exception> {
    if let Some(text) = common::decode(bytes, name) {
        return Ok(text);
    }
    Ok(Cow::Owned(String::from_utf16_lossy(&legacy(
        host, bytes, name,
    )?)))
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
pub(crate) fn decode<'a>(
    host: &Codecs,
    bytes: &'a [u8],
    filename: &[u8],
) -> Result<Cow<'a, str>, String> {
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
    mapped_text(host, text, charset, Mapping::Keep).map_err(|e| e.to_string())
}

/// One ICU iterator per filter operation. Drop it before the UI can
/// replace its locale's collator or begin a different query.
pub(crate) struct Matcher(UniquePtr<ffi::Search>);

impl Matcher {
    pub(crate) fn new(mut search: UniquePtr<ffi::Search>, query: &str) -> Result<Self, String> {
        // Only the query is normalized. Candidates can include native folder bytes.
        let engine = search.as_mut().ok_or("Missing search adapter")?;
        let term = decode(engine.codecs(), query.as_bytes(), &[])?;
        engine
            .set_term(term.encode_utf16().collect())
            .map_err(|error| error.to_string())?;
        Ok(Self(search))
    }

    pub(crate) fn matches(&mut self, text: &[u8]) -> Result<bool, cxx::Exception> {
        self.0.pin_mut().matches(wide(text))
    }
}

// Sort keys are byte strings and preserve the original bytes following
// a UTF-8 signature, including embedded NULs and invalid sequences.
fn decode_bytes<'a>(host: &Codecs, bytes: &'a [u8]) -> Result<Cow<'a, [u8]>, cxx::Exception> {
    let (text, charset) = source(bytes);
    if charset == "UTF-8" {
        return Ok(Cow::Borrowed(text));
    }
    Ok(match mapped_text(host, text, charset, Mapping::Keep)? {
        Cow::Borrowed(s) => Cow::Borrowed(s.as_bytes()),
        Cow::Owned(s) => Cow::Owned(s.into_bytes()),
    })
}

#[cfg(feature = "native-tests")]
fn converted_bytes(host: &Codecs, bytes: &[u8]) -> Result<Vec<u8>, cxx::Exception> {
    decode_bytes(host, bytes).map(Cow::into_owned)
}

fn mapped_text<'a>(
    host: &Codecs,
    text: &'a [u8],
    charset: &str,
    mapping: Mapping,
) -> Result<Cow<'a, str>, cxx::Exception> {
    let mut mapped = if mapping == Mapping::Keep {
        if charset == "UTF-8" {
            String::from_utf8_lossy(text)
        } else {
            read_as(host, text, charset)?
        }
    } else {
        let input = unicode(host, text, charset)?;
        let locale = crate::settings::icu_locale();
        let result = fill(input.len(), |dest| host.map(&input, dest, mapping, &locale))?;
        Cow::Owned(String::from_utf16_lossy(&result))
    };
    // A legacy decoder may emit its own leading signature.
    if mapped.as_bytes().starts_with(BOM) {
        mapped.to_mut().drain(..BOM.len());
    }
    Ok(mapped)
}

pub(crate) fn map_case(
    host: &Codecs,
    bytes: &[u8],
    mapping: Mapping,
) -> Result<String, cxx::Exception> {
    let (text, charset) = source(bytes);
    mapped_text(host, text, charset, mapping).map(Cow::into_owned)
}

pub(crate) fn case_equal(
    host: &Codecs,
    left: &[u8],
    right: &[u8],
    assume_utf8: bool,
) -> Result<bool, cxx::Exception> {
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
    host.folded_equal(&unicode(host, a, ac)?, &unicode(host, b, bc)?)
}

#[cfg(feature = "native-tests")]
fn right_to_left(host: &Codecs, bytes: &[u8]) -> Result<bool, cxx::Exception> {
    let (text, charset) = source(bytes);
    let result = host.paragraph(&legacy(host, text, charset)?)?;
    Ok(paragraph_rtl(text, result, |message| {
        record(System::I18N, Level::Warning, message)
    }))
}

#[cfg(any(test, feature = "native-tests"))]
fn paragraph_rtl(text: &[u8], result: ffi::Paragraph, warn: impl FnOnce(&[u8])) -> bool {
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
    fn owned_bytes_preserve_embedded_nuls_and_native_encoding() {
        cxx::let_cxx_string!(value = b"A\x00\xffz");
        assert_eq!(owned_bytes(&value), b"A\x00\xffz");
    }

    #[test]
    fn direction_failure_reports_the_original_bytes_and_assumes_ltr() {
        let failure = ffi::Paragraph {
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
