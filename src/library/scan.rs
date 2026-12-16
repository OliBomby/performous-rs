use std::fs::{self, ReadDir};
use std::io;
use std::path::{Path, PathBuf};

pub struct Folder {
    pub name: Vec<u8>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Event {
    File,
    Ignored,
    DepthLimit,
    Error,
    Done,
    Continue,
}

pub struct Entry {
    pub event: Event,
    pub path: Vec<u8>,
    pub message: String,
}

pub struct Scan {
    stack: Vec<ReadDir>,
}

#[cfg(unix)]
pub(crate) fn native_path(bytes: &[u8]) -> io::Result<&Path> {
    use std::os::unix::ffi::OsStrExt;
    Ok(Path::new(std::ffi::OsStr::from_bytes(bytes)))
}

#[cfg(not(unix))]
pub(crate) fn native_path(bytes: &[u8]) -> io::Result<&Path> {
    std::str::from_utf8(bytes)
        .map(Path::new)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

pub(crate) fn path(bytes: &[u8]) -> io::Result<PathBuf> {
    native_path(bytes).map(Path::to_path_buf)
}

pub fn scan(root: &[u8]) -> io::Result<Box<Scan>> {
    Ok(Box::new(Scan {
        stack: vec![fs::read_dir(path(root)?)?],
    }))
}

/// The path picker lists one level, following directory symlinks. Keep
/// names in native filesystem order, including non-UTF-8 names on Unix.
pub fn folders(root: &[u8], hidden: bool) -> io::Result<Vec<Folder>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path(root)?)? {
        let entry = entry?;
        let name = entry.file_name();
        if !hidden && name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() || (kind.is_symlink() && entry.path().is_dir()) {
            names.push(name);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        // std::filesystem::path compares UTF-16 code units on Windows.
        names.sort_unstable_by(|a, b| a.encode_wide().cmp(b.encode_wide()));
    }
    #[cfg(not(windows))]
    names.sort_unstable();
    Ok(names
        .into_iter()
        .map(|name| Folder {
            name: name.into_encoded_bytes(),
        })
        .collect())
}

fn candidate(name: &[u8]) -> bool {
    name.eq_ignore_ascii_case(b"song.ini")
        || name.eq_ignore_ascii_case(b"notes.xml")
        || name
            .get(name.len().saturating_sub(4)..)
            .is_some_and(|s| s.eq_ignore_ascii_case(b".txt"))
        || name
            .get(name.len().saturating_sub(3)..)
            .is_some_and(|s| s.eq_ignore_ascii_case(b".sm"))
}

fn event(kind: Event, file: PathBuf) -> Entry {
    Entry {
        event: kind,
        path: file.into_os_string().into_encoded_bytes(),
        message: String::new(),
    }
}

impl Scan {
    /// Yield to the caller periodically even in trees without any charts so
    /// that shutdown can cancel the walk. Keep native directory iteration
    /// order, including repeated paths through directory symlinks.
    pub fn step(&mut self) -> Entry {
        match self.walk() {
            Ok(entry) => entry,
            Err(e) => Entry {
                event: Event::Error,
                path: Vec::new(),
                message: e.to_string(),
            },
        }
    }

    fn walk(&mut self) -> io::Result<Entry> {
        for _ in 0..64 {
            let Some(current) = self.stack.last_mut() else {
                return Ok(event(Event::Done, PathBuf::new()));
            };
            let Some(item) = current.next() else {
                self.stack.pop();
                continue;
            };
            let item = item?;
            let ty = item.file_type()?;
            if ty.is_dir() || (ty.is_symlink() && item.path().is_dir()) {
                if self.stack.len() > 10 {
                    return Ok(event(Event::DepthLimit, item.path()));
                }
                self.stack.push(fs::read_dir(item.path())?);
                continue;
            }
            let name = item.file_name();
            let bytes = name.as_encoded_bytes();
            if candidate(bytes) {
                let ignored = bytes.starts_with(b"._") || bytes.starts_with(b".#");
                return Ok(event(
                    if ignored { Event::Ignored } else { Event::File },
                    item.path(),
                ));
            }
        }
        Ok(event(Event::Continue, PathBuf::new()))
    }
}
