use std::ffi::OsString;
use std::fs::{self, ReadDir};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum Event {
    File(PathBuf),
    Ignored(PathBuf),
    DepthLimit(PathBuf),
    /// Yield periodically so a large tree without charts can still be cancelled.
    Continue,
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

pub fn scan(root: &Path) -> io::Result<Scan> {
    Ok(Scan {
        stack: vec![fs::read_dir(root)?],
    })
}

/// The path picker lists one level, following directory symlinks. Keep
/// names in native filesystem order, including non-UTF-8 names on Unix.
pub fn folders(root: &Path, hidden: bool) -> io::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(root)? {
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
    Ok(names)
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

impl Iterator for Scan {
    type Item = io::Result<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        self.walk().transpose()
    }
}

impl Scan {
    // Keep native iteration order, including repeated paths through directory symlinks.
    fn walk(&mut self) -> io::Result<Option<Event>> {
        for _ in 0..64 {
            let Some(current) = self.stack.last_mut() else {
                return Ok(None);
            };
            let Some(item) = current.next() else {
                self.stack.pop();
                continue;
            };
            let item = item?;
            let ty = item.file_type()?;
            if ty.is_dir() || (ty.is_symlink() && item.path().is_dir()) {
                if self.stack.len() > 10 {
                    return Ok(Some(Event::DepthLimit(item.path())));
                }
                self.stack.push(fs::read_dir(item.path())?);
                continue;
            }
            let name = item.file_name();
            let bytes = name.as_encoded_bytes();
            if candidate(bytes) {
                let ignored = bytes.starts_with(b"._") || bytes.starts_with(b".#");
                return Ok(Some(if ignored {
                    Event::Ignored(item.path())
                } else {
                    Event::File(item.path())
                }));
            }
        }
        Ok(Some(Event::Continue))
    }
}
