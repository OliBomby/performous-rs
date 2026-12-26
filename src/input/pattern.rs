//! Device names from SDL and PortMidi can contain arbitrary bytes.
use regex::bytes::{Regex, RegexBuilder};

pub(super) fn compile(pattern: &str) -> Result<Regex, String> {
    RegexBuilder::new(pattern)
        .unicode(false)
        .crlf(true)
        .build()
        .map_err(|error| format!("Invalid device regex {pattern:?}: {error}"))
}

#[test]
fn filters_match_raw_bytes_and_exclude_both_line_endings() {
    let pattern = compile(r"^Pad.\d$").unwrap();
    assert!(pattern.is_match(b"Pad\xff5"));
    assert!(!pattern.is_match(b"Pad\r5"));
    assert!(!pattern.is_match(b"Pad\n5"));
}
