//! Share parent directory resolution across a single search or file-time
//! sort. Never cache resolved paths across changes to the library.
use super::{Name, path};
use crate::library::native_path;
use std::borrow::Cow;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

pub struct LogPaths {
    base: PathBuf,
    parents: HashMap<PathBuf, PathBuf>,
    target: PathBuf,
}

pub fn log_paths(base: &[u8]) -> io::Result<Box<LogPaths>> {
    Ok(Box::new(LogPaths {
        base: path(base)?,
        parents: HashMap::new(),
        target: PathBuf::new(),
    }))
}

impl LogPaths {
    /// Reuse storage for each row in the same query. Windows still has
    /// to convert the resolved filename to the native narrow encoding.
    pub(crate) fn label(&mut self, directory: &[u8]) -> io::Result<Cow<'_, [u8]>> {
        let bytes = match self.resolve(native_path(directory)?) {
            Some(()) => Cow::Borrowed(self.target.as_os_str().as_encoded_bytes()),
            None => Cow::Owned(
                super::display_path(directory, self.base.as_os_str().as_encoded_bytes())?.bytes,
            ),
        };
        #[cfg(windows)]
        return super::narrow_bytes(&bytes).map(Cow::Owned);
        #[cfg(not(windows))]
        Ok(bytes)
    }

    /// Missing directories and symlink leaves need full path resolution.
    pub fn folder(&mut self, directory: &[u8]) -> Name {
        match native_path(directory)
            .ok()
            .and_then(|dir| self.resolve(dir))
        {
            Some(()) => self.target.clone().into(),
            None => Name::default(),
        }
    }

    fn resolve(&mut self, dir: &Path) -> Option<()> {
        let parent = dir.parent()?;
        let leaf = dir.file_name()?;
        if parent.as_os_str().is_empty() || self.base.as_os_str().is_empty() {
            return None;
        }
        // Check the final component without following a possible link. A
        // trailing slash or dot can force traversal even with symlink_metadata.
        if !dir
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(leaf.as_encoded_bytes())
            || dir.symlink_metadata().ok()?.is_symlink()
        {
            return None;
        }
        let parent = if let Some(resolved) = self.parents.get(parent) {
            resolved
        } else {
            let resolved = dunce::canonicalize(parent).ok()?;
            self.parents.entry(parent.to_owned()).or_insert(resolved)
        };
        // Keep the installation folder name for its descendants.
        // The installation folder itself is always shown in full.
        let prefix = if parent.starts_with(&self.base) {
            parent.strip_prefix(self.base.parent()?).ok()?
        } else {
            parent
        };
        self.target.clear();
        self.target.push(prefix);
        self.target.push(leaf);
        Some(())
    }
}

#[test]
#[cfg(unix)]
fn labels_borrow_reusable_storage_only_for_resolved_folders() -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let base = dunce::canonicalize(env!("CARGO_MANIFEST_DIR"))?.join("src");
    let bytes = base.as_os_str().as_bytes();
    let mut names = log_paths(bytes)?;
    let first = base.join("library");
    let second = base.join("graph");
    let label = names.label(first.as_os_str().as_bytes())?;
    assert!(matches!(label, Cow::Borrowed(_)));
    assert_eq!(label.as_ref(), b"src/library");
    let ptr = label.as_ptr();
    let next = names.label(second.as_os_str().as_bytes())?;
    assert_eq!(next.as_ptr(), ptr);
    assert_eq!(next.as_ref(), b"src/graph");
    assert_eq!(names.label(bytes)?.as_ref(), bytes);
    assert!(matches!(names.label(b"")?, Cow::Owned(_)));
    assert_eq!(names.label(b"")?.as_ref(), b"<blank>");
    Ok(())
}
