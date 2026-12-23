//! GNU message catalogs for the desktop. Each language chooses a single
//! catalog. Missing entries use the source text, including raw path bytes.
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::{LazyLock, RwLock};

type Table = HashMap<Vec<u8>, Vec<u8>>;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid message catalog")
}

fn parse(data: &[u8], encoding: &str) -> io::Result<Table> {
    let word = match data.first_chunk::<4>().copied().map(u32::from_le_bytes) {
        Some(0x950412de) => u32::from_le_bytes,
        Some(0xde120495) => u32::from_be_bytes,
        _ => return Err(invalid()),
    };
    let read = |bytes: &[u8]| word(bytes.first_chunk::<4>().copied().unwrap()) as usize;
    let header = data.first_chunk::<28>().ok_or_else(invalid)?;
    let len = read(&header[8..]).checked_mul(8).ok_or_else(invalid)?;
    let rows = |offset: usize| {
        data.get(offset..)?
            .get(..len)
            .map(|table| table.as_chunks::<8>().0)
    };
    let ids = rows(read(&header[12..])).ok_or_else(invalid)?;
    let values = rows(read(&header[16..])).ok_or_else(invalid)?;
    let entry = |row: &[u8; 8]| {
        let start = read(&row[4..]);
        let len = read(row);
        let bytes = data.get(start..)?;
        if *bytes.get(len)? != 0 {
            return None;
        }
        // Performous uses singular lookups even for formatted counts.
        bytes[..len].split(|&b| b == 0).next()
    };
    let mut messages = Table::new();
    for (id, value) in ids.iter().zip(values) {
        let id = entry(id).ok_or_else(invalid)?;
        let value = entry(value).ok_or_else(invalid)?;
        if id.is_empty() || id.contains(&4) || value.is_empty() {
            continue;
        }
        let text = std::str::from_utf8(value).map_err(|_| invalid())?;
        messages.insert(id.to_vec(), transcode(text, encoding));
    }
    Ok(messages)
}

// Shipped catalogs and explicit language choices use UTF-8. Auto can
// request a legacy codeset or omit it, in which case gettext uses ASCII.
fn transcode(text: &str, encoding: &str) -> Vec<u8> {
    if encoding.eq_ignore_ascii_case("UTF-8") || encoding.eq_ignore_ascii_case("UTF8") {
        return text.as_bytes().to_vec();
    }
    let page = crate::encoding::page(encoding);
    text.chars()
        .filter_map(|ch| {
            if ch.is_ascii() {
                Some(ch as u8)
            } else {
                page?.iter().position(|&c| c == ch).map(|i| i as u8 + 128)
            }
        })
        .collect()
}

struct Locale<'a> {
    language: String,
    region: String,
    variant: String,
    encoding: &'a str,
}

impl<'a> Locale<'a> {
    fn new(name: &'a str) -> Self {
        let (name, variant) = name.split_once('@').unwrap_or((name, ""));
        let (name, encoding) = name.split_once('.').unwrap_or((name, "US-ASCII"));
        let mut parts = name.split(['_', '-']);
        let language = parts.next().unwrap_or_default().to_ascii_lowercase();
        let region = parts.next().unwrap_or_default().to_ascii_uppercase();
        Self {
            language,
            region,
            variant: variant.to_ascii_lowercase(),
            encoding,
        }
    }

    fn directories(&self) -> Vec<String> {
        let mut names = vec![self.language.clone()];
        if !self.region.is_empty() {
            names.insert(0, format!("{}_{}", self.language, self.region));
        }
        if !self.variant.is_empty() {
            let variants = names
                .iter()
                .map(|name| format!("{name}@{}", self.variant))
                .collect::<Vec<_>>();
            names.splice(..0, variants);
        }
        names
    }

    fn load(&self, paths: &[PathBuf]) -> io::Result<Table> {
        for name in self.directories() {
            if name.is_empty() || name.contains(['/', '\\', ':']) {
                continue;
            }
            for path in paths {
                let file = path.join(&name).join("LC_MESSAGES/Performous.mo");
                if let Ok(data) = std::fs::read(file) {
                    return parse(&data, self.encoding);
                }
            }
        }
        Ok(Table::new())
    }
}

#[derive(Default)]
struct Catalogs {
    paths: Vec<PathBuf>,
    tables: HashMap<String, Table>,
    current: String,
}

static CATALOGS: LazyLock<RwLock<Catalogs>> = LazyLock::new(Default::default);

pub(super) fn open(paths: Vec<PathBuf>) {
    *CATALOGS.write().unwrap_or_else(|e| e.into_inner()) = Catalogs {
        paths,
        ..Default::default()
    };
}

pub(super) fn preload(key: &str) -> io::Result<()> {
    let mut catalogs = CATALOGS.write().unwrap_or_else(|e| e.into_inner());
    if !catalogs.tables.contains_key(key) {
        let table = Locale::new(key).load(&catalogs.paths)?;
        catalogs.tables.insert(key.into(), table);
    }
    Ok(())
}

pub(super) fn select(key: &str) -> io::Result<()> {
    preload(key)?;
    CATALOGS.write().unwrap_or_else(|e| e.into_inner()).current = key.into();
    Ok(())
}

pub(super) fn bytes(key: &[u8]) -> Vec<u8> {
    let catalogs = CATALOGS.read().unwrap_or_else(|e| e.into_inner());
    catalogs
        .tables
        .get(&catalogs.current)
        .and_then(|table| table.get(key))
        .map_or_else(|| key.to_vec(), Clone::clone)
}

pub(crate) fn translate(key: &str) -> String {
    String::from_utf8(bytes(key.as_bytes()))
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(word: fn(u32) -> [u8; 4]) -> Vec<u8> {
        // Empty metadata followed by a plural entry (first form only).
        let mut bytes = [0x950412de, 0, 2, 28, 44, 0, 0, 0, 60, 10, 61, 0, 60, 11, 72]
            .into_iter()
            .flat_map(word)
            .collect::<Vec<_>>();
        bytes.extend_from_slice(b"\0Song\0Songs\0Lied\0Lieder\0");
        bytes
    }

    #[test]
    fn both_byte_orders_and_singular_form() {
        for word in [u32::to_le_bytes as fn(_) -> _, u32::to_be_bytes] {
            let bytes = fixture(word);
            let table = parse(&bytes, "UTF-8").unwrap();
            assert_eq!(table.len(), 1);
            assert_eq!(table[b"Song".as_slice()], b"Lied");
            for end in 0..bytes.len() {
                assert!(parse(&bytes[..end], "UTF-8").is_err(), "{end}");
            }
        }
    }

    #[test]
    fn rejects_invalid_offsets_before_allocation() {
        for index in [0, 8, 12, 16, 36, 40, 52, 56] {
            let mut bytes = fixture(u32::to_le_bytes);
            bytes[index..index + 4].fill(0xff);
            assert!(parse(&bytes, "UTF-8").is_err());
        }
    }

    #[test]
    fn auto_with_explicit_or_missing_codeset() {
        assert_eq!(transcode("Activé", "UTF8"), "Activé".as_bytes());
        assert_eq!(transcode("Activé", "ISO-8859-1"), b"Activ\xe9");
        assert_eq!(transcode("Activé", Locale::new("fr").encoding), b"Activ");
    }

    #[test]
    fn language_and_variant_before_unmodified_region() {
        let locale = Locale::new("FR-ca.utf8@EURO");
        assert_eq!(
            locale.directories(),
            ["fr_CA@euro", "fr@euro", "fr_CA", "fr"]
        );
        assert_eq!(Locale::new("pt").directories(), ["pt"]);
        assert_eq!(Locale::new("zh_CN.UTF-8").directories(), ["zh_CN", "zh"]);
    }
}
