//! Shared XML input and libxml-compatible escaping.
use crate::encoding::transcode;
use crate::library::path;
use crate::logging::{
    record,
    types::{Level, System},
};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

pub(crate) fn parse(text: &str, nodes_limit: u32) -> Result<roxmltree::Document<'_>, String> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(text, options).map_err(|e| e.to_string())
}

pub(crate) fn non_utf8_encoding(bytes: &[u8]) -> Option<&str> {
    let input = bytes.strip_prefix(b"<?xml")?;
    let end = input.iter().position(|&b| b == b'?')?;
    let declaration = std::str::from_utf8(&input[..end]).ok()?;
    let (_, rest) = declaration.split_once("encoding")?;
    let value = rest.trim_ascii_start().strip_prefix('=')?;
    let mut chars = value.trim_ascii_start().chars();
    let quote @ ('\'' | '"') = chars.next()? else {
        return None;
    };
    let (encoding, _) = chars.as_str().split_once(quote)?;
    if encoding.is_empty()
        || encoding.eq_ignore_ascii_case("utf-8")
        || encoding.eq_ignore_ascii_case("utf8")
    {
        return None;
    }
    Some(encoding)
}

pub fn xml_encoding(bytes: &[u8]) -> String {
    non_utf8_encoding(bytes).unwrap_or_default().into()
}

pub fn read_xml(filename: &[u8]) -> io::Result<Vec<u8>> {
    let path = path(filename)?;
    if !path.is_file() {
        return Err(io::Error::other("Expected a regular XML file"));
    }
    fs::read(path)
}

pub(crate) fn read_document(filename: &[u8]) -> Result<String, String> {
    let bytes = read_xml(filename).map_err(|e| e.to_string())?;
    decode_xml(bytes)
}

fn decode_xml(bytes: Vec<u8>) -> Result<String, String> {
    decode_document(bytes, transcode)
}

pub(crate) fn load_layer<T>(
    filename: &Path,
    system: System,
    parse: impl FnOnce(&str) -> Result<T, String>,
) -> Result<Option<T>, String> {
    layer(
        filename,
        system,
        |file| {
            crate::assets::locations()
                .label_bytes(file)
                .map_err(|e| e.to_string())
        },
        |raw| parse(&decode_xml(raw)?),
    )
}

// Settings check for existence, controller definitions require a regular
// file. A missing user override leaves the shared definitions in place.
fn layer<T>(
    filename: &Path,
    system: System,
    display: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    parse: impl FnOnce(Vec<u8>) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let controllers = system == System::CONTROLLERS;
    let found = match filename.metadata() {
        Ok(meta) => !controllers || meta.is_file(),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            false
        }
        Err(e) => return Err(format!("{}:{e}", filename.display())),
    };
    let bytes = filename.as_os_str().as_encoded_bytes();
    let label = display(bytes)?;
    if !found {
        record(
            system,
            Level::Info,
            &[b"File not found=", label.as_slice(), b", skipping."].concat(),
        );
        return Ok(None);
    }
    let suffix = if controllers { "." } else { "" };
    record(
        system,
        Level::Info,
        &[b"Parsing file=", label.as_slice(), suffix.as_bytes()].concat(),
    );
    read_xml(bytes)
        .map_err(|e| e.to_string())
        .and_then(parse)
        .map(Some)
        .map_err(|e| format!("{}:{e}", filename.display()))
}

fn decode_document(
    bytes: Vec<u8>,
    transcode: impl FnOnce(&[u8], &str) -> Result<String, String>,
) -> Result<String, String> {
    match non_utf8_encoding(&bytes) {
        Some(encoding) => transcode(&bytes, encoding),
        None => String::from_utf8(bytes).map_err(|e| e.to_string()),
    }
}

// Match libxml's UTF-8 output, including whitespace references in attributes.
pub(crate) fn escape(out: &mut impl Write, text: &str, attribute: bool) -> io::Result<()> {
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' if attribute => "&quot;",
            b'\r' => "&#13;",
            b'\t' if attribute => "&#9;",
            b'\n' if attribute => "&#10;",
            b'\t' | b'\n' => continue,
            0..=31 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid XML control character",
                ));
            }
            _ => continue,
        };
        out.write_all(&text.as_bytes()[start..index])?;
        out.write_all(entity.as_bytes())?;
        start = index + 1;
    }
    out.write_all(&text.as_bytes()[start..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_uses_the_original_buffer_and_rejects_invalid_bytes() {
        for text in ["<name>舞台</name>", "<?xml encoding='Utf8'?><x/>"] {
            let bytes = text.as_bytes().to_vec();
            let start = bytes.as_ptr();
            let document = decode_document(bytes, |_, _| unreachable!()).unwrap();
            assert_eq!(document, text);
            assert_eq!(document.as_ptr(), start);
        }
        assert!(decode_document(vec![0xff], |_, _| unreachable!()).is_err());
    }

    #[test]
    fn legacy_xml_passes_the_whole_file_to_the_declared_converter() {
        let bytes = b"<?xml version='1.0' encoding='ISO-8859-1'?><name>caf\xe9</name>";
        let text = decode_document(bytes.to_vec(), |raw, encoding| {
            assert_eq!(raw, bytes);
            assert_eq!(encoding, "ISO-8859-1");
            Ok(raw.iter().copied().map(char::from).collect())
        })
        .unwrap();
        assert!(text.ends_with("<name>café</name>"));
        let error = decode_document(bytes.to_vec(), |_, _| Err("conversion failed".into()));
        assert_eq!(error.unwrap_err(), "conversion failed");
    }
}

#[cfg(test)]
mod layers {
    use super::*;
    use crate::logging::types::System;
    use std::path::Path;

    fn read(path: &Path, system: System) -> Result<Option<String>, String> {
        layer(
            path,
            system,
            |file| Ok(file.to_vec()),
            |bytes| String::from_utf8(bytes).map_err(|e| e.to_string()),
        )
    }

    #[test]
    fn controller_directories_are_skipped_but_settings_directories_are_errors() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
        assert_eq!(read(&path, System::CONTROLLERS).unwrap(), None);
        assert!(read(&path, System::CONFIG).is_err());
        assert_eq!(
            read(&path.join("missing.xml"), System::CONFIG).unwrap(),
            None
        );
    }

    #[test]
    fn controller_and_settings_parse_errors_identify_the_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/config/controllers.xml");
        for system in [System::CONTROLLERS, System::CONFIG] {
            let error = layer(
                &path,
                system,
                |file| Ok(file.to_vec()),
                |_| Err::<(), _>("bad entry".to_string()),
            )
            .unwrap_err();
            assert_eq!(error, format!("{}:bad entry", path.display()));
        }
    }
}
