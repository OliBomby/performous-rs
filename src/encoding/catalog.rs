//! Catalog keys always compare as UTF-8, but unreliable charset guesses
//! still emit one diagnostic per operand and comparison.
use super::{BOM, Level, System, detector, record, uncertain};
use std::cell::RefCell;

pub(super) fn field(bytes: &[u8]) -> &[u8] {
    // The scanner and browser can compare unrelated songs concurrently.
    thread_local! {
        static FIELDS: RefCell<Diagnostics> = RefCell::default();
    }
    FIELDS.with_borrow_mut(|fields| {
        let Ok(value) = fields.check(
            bytes,
            |raw| Ok::<_, std::convert::Infallible>(detector::detect(raw)),
            |msg| record(System::I18n, Level::Info, msg),
        );
        value
    })
}

#[derive(Default)]
struct Field {
    bytes: Vec<u8>,
    warning: Option<Vec<u8>>,
}

#[derive(Default)]
struct Diagnostics {
    // Keep the artist and title on both sides of the comparison.
    recent: Vec<Field>,
}

impl Diagnostics {
    fn check<'a, E>(
        &mut self,
        bytes: &'a [u8],
        guess: impl FnOnce(&[u8]) -> Result<(&'static str, bool), E>,
        report: impl FnOnce(&[u8]),
    ) -> Result<&'a [u8], E> {
        if let Some(text) = bytes.strip_prefix(BOM) {
            return Ok(text);
        }
        if let Some(index) = self.recent.iter().position(|field| field.bytes == bytes) {
            self.recent[..=index].rotate_right(1);
            if let Some(message) = &self.recent[0].warning {
                report(message);
            }
            return Ok(bytes);
        }
        let (charset, reliable) = guess(bytes)?;
        let warning = (!reliable).then(|| uncertain(bytes, charset));
        if let Some(message) = &warning {
            report(message);
        }
        // Do not retain oversized tags or match only a truncated sample.
        if bytes.len() <= 256 {
            if self.recent.len() < 4 {
                self.recent.push(Field::default());
            }
            self.recent.rotate_right(1);
            let field = &mut self.recent[0];
            field.bytes.clear();
            field.bytes.extend_from_slice(bytes);
            field.warning = warning;
        }
        Ok(bytes)
    }
}

#[test]
fn repeated_catalog_fields_keep_each_warning_and_strip_only_one_signature() {
    let mut cache = Diagnostics::default();
    let mut calls = 0;
    let mut messages = Vec::new();
    let mut guess = |raw: &[u8]| {
        calls += 1;
        Ok::<_, ()>(("UTF-8", raw == b"track"))
    };
    let mut emit = |msg: &[u8]| messages.push(msg.to_vec());
    for _ in 0..3 {
        for bytes in [b"\xff\0".as_slice(), b"track", b"\xef\xbb\xbf\xef\xbb\xbf"] {
            let actual = cache.check(bytes, &mut guess, &mut emit).unwrap();
            assert_eq!(actual, bytes.strip_prefix(BOM).unwrap_or(bytes));
        }
    }
    assert_eq!(messages, vec![uncertain(b"\xff\0", "UTF-8"); 3]);
    assert_eq!(calls, 2);
}

#[test]
fn failed_guesses_and_long_tags_are_never_reused() {
    let mut fields = Diagnostics::default();
    let fail = |_: &[u8]| Err("unavailable");
    assert_eq!(fields.check(b"xxxxx", fail, |_| {}), Err("unavailable"));
    for length in [5, 256, 257] {
        let bytes = vec![b'x'; length];
        let exact = fields
            .check(
                &bytes,
                |_| Ok::<_, &str>(("UTF-8", true)),
                |_| unreachable!(),
            )
            .unwrap();
        assert_eq!(exact, bytes);
        let retry = fields.check(&bytes, fail, |_| unreachable!());
        assert_eq!(retry.is_err(), length > 256);
    }
}
