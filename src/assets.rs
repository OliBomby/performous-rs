//! Native resource search paths, font discovery and background loading.

mod backgrounds;
mod install;
mod log_paths;
mod resolve;
mod search;
pub use backgrounds::{Backgrounds, backgrounds};
pub use install::system_paths;
pub use log_paths::{LogPaths, log_paths};
pub(crate) use resolve::relative_name;
pub use resolve::{display_path, resolve_roots};
pub use search::{Installation, bootstrap, installation, locations, open_installation};

use crate::library::path;
use ffi::{Lookup, Name};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[allow(unsafe_code)]
#[cfg_attr(not(performous_bridge), performous_shared_types::data)]
#[cxx::bridge(namespace = "assets")]
mod native {
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Name {
        bytes: Vec<u8>,
    }
    #[derive(Default)]
    struct SystemPaths {
        base: Name,
        share: Name,
        locale: Name,
        system: Name,
        home: Name,
        config: Name,
        data: Name,
        cache: Name,
        migrated: bool,
    }
    #[cfg(feature = "native-tests")]
    extern "Rust" {
        #[derive(ExternType)]
        type Installation;
        #[cxx_name = "open_installation"]
        fn boxed_installation(paths: SystemPaths) -> Result<Box<Installation>>;
    }
}

pub mod ffi {
    pub use super::native::*;

    #[derive(Default)]
    pub struct Lookup {
        pub found: Name,
        pub tried: Vec<Name>,
    }
}

#[cfg(feature = "native-tests")]
fn boxed_installation(paths: ffi::SystemPaths) -> io::Result<Box<Installation>> {
    open_installation(paths).map(Box::new)
}

// MinGW's narrow and UTF-8 path constructors validate the same byte
// sequences. Neither direction replaces invalid characters.
#[cfg(all(windows, target_env = "gnu"))]
pub(crate) fn path_bytes(bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    std::str::from_utf8(bytes).map_err(|_| {
        io::Error::other("filesystem error: Cannot convert character sequence: Invalid or incomplete multibyte or wide character")
    })?;
    Ok(Cow::Borrowed(bytes))
}

#[cfg(all(windows, not(target_env = "gnu")))]
pub(crate) fn path_bytes(bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    crate::logging::ffi::native_path(bytes)
        .map(Cow::Owned)
        .map_err(io::Error::other)
}

pub(crate) fn from_narrow(bytes: &[u8]) -> io::Result<PathBuf> {
    #[cfg(windows)]
    return path(&path_bytes(bytes)?);
    #[cfg(not(windows))]
    path(bytes)
}

pub(crate) fn narrow_bytes(bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    #[cfg(all(windows, target_env = "gnu"))]
    return path_bytes(bytes);
    #[cfg(all(windows, not(target_env = "gnu")))]
    return crate::logging::ffi::narrow_path(bytes)
        .map(Cow::Owned)
        .map_err(io::Error::other);
    #[cfg(not(windows))]
    Ok(Cow::Borrowed(bytes))
}

fn into_narrow(bytes: impl AsRef<[u8]> + Into<Vec<u8>>) -> io::Result<Vec<u8>> {
    match narrow_bytes(bytes.as_ref())? {
        Cow::Borrowed(_) => Ok(bytes.into()),
        Cow::Owned(converted) => Ok(converted),
    }
}

// Fontconfig and librsvg use desktop narrow filenames on Windows.
// Preserve raw Unix path bytes.
pub(crate) fn graphics_file(
    bytes: impl AsRef<[u8]> + Into<Vec<u8>>,
) -> io::Result<std::ffi::CString> {
    std::ffi::CString::new(into_narrow(bytes)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))
}

pub(crate) fn narrow(name: Name) -> io::Result<Vec<u8>> {
    into_narrow(name.bytes)
}

impl From<PathBuf> for Name {
    fn from(value: PathBuf) -> Self {
        Self {
            bytes: value.into_os_string().into_encoded_bytes(),
        }
    }
}

#[derive(Default)]
pub struct Roots {
    home: PathBuf,
    directories: Vec<PathBuf>,
}

pub fn roots(home: &[u8], directories: impl AsRef<[Name]>) -> io::Result<Roots> {
    Ok(Roots {
        home: path(home)?,
        directories: directories
            .as_ref()
            .iter()
            .map(|dir| path(&dir.bytes))
            .collect::<io::Result<_>>()?,
    })
}

impl Roots {
    pub fn expand(&self, value: &[u8]) -> io::Result<Vec<Name>> {
        let mut result = Vec::new();
        self.expand_into(value, &mut result)?;
        Ok(result)
    }

    /// Keep repeated directories. Each occurrence publishes songs in scan order,
    /// even when the cache lets them share the same live song object.
    pub fn song_folders(&self, system: &[Name], user: &[Name]) -> io::Result<Vec<Name>> {
        let mut result = Vec::with_capacity(system.len() + user.len());
        for folder in system.iter().chain(user) {
            self.expand_into(&folder.bytes, &mut result)?;
        }
        Ok(result)
    }

    fn expand_into(&self, value: &[u8], result: &mut Vec<Name>) -> io::Result<()> {
        let value = path(value)?;
        let mut components = value.components();
        match components.next().map(|c| c.as_os_str().as_encoded_bytes()) {
            Some(b"~") => result.push(self.home.join(components.as_path()).into()),
            Some(b"DATADIR") => {
                for dir in &self.directories {
                    result.push(dir.join(components.as_path()).into());
                }
            }
            _ => result.push(value.into()),
        }
        Ok(())
    }

    /// DATADIR expands against the previous set before resolving the next one.
    pub fn directories(
        &self,
        data: &[u8],
        share: &[u8],
        extra: Vec<Name>,
    ) -> io::Result<Vec<Name>> {
        let mut dirs = vec![path(data)?.into(), path(share)?.into()];
        #[cfg(not(windows))]
        {
            let paths = std::env::var_os("XDG_DATA_DIRS")
                .unwrap_or_else(|| "/usr/local/share/:/usr/share/".into());
            // The original getline loop keeps internal empty paths only.
            let bytes = paths.as_encoded_bytes();
            let mut parts = bytes.split(|&c| c == b':');
            if bytes.is_empty() || bytes.ends_with(b":") {
                parts.next_back();
            }
            for part in parts {
                dirs.push(path(part)?.join("performous").into());
            }
        }
        for item in extra {
            self.expand_into(&item.bytes, &mut dirs)?;
        }
        Ok(dirs)
    }

    pub fn themes(&self) -> io::Result<Vec<Name>> {
        let mut names = BTreeSet::new();
        for dir in &self.directories {
            let themes = dir.join("themes");
            if !themes.is_dir() {
                continue;
            }
            for entry in fs::read_dir(themes)? {
                let entry = entry?;
                if entry.path().is_dir() {
                    names.insert(entry.file_name());
                }
            }
        }
        Ok(names.into_iter().map(|s| PathBuf::from(s).into()).collect())
    }

    // Search each infix in *all* roots before advancing to the next one.
    // Keep repeated theme roots so diagnostics on a miss also match.
    fn candidates<'a>(&'a self, theme: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
        let prefix = |name: &str| Path::new("themes").join(name);
        let first = (!theme.is_empty() && theme != "default").then(|| prefix(theme));
        let themes = [theme, "default"].into_iter().flat_map(move |name| {
            let base = prefix(name);
            let www = base.join("www");
            [base, www.clone()].into_iter().chain(
                ["js", "css", "images", "fonts"]
                    .into_iter()
                    .map(move |sub| www.join(sub)),
            )
        });
        first
            .into_iter()
            .chain(themes)
            .chain([PathBuf::new()])
            .flat_map(|infix| self.directories.iter().map(move |root| root.join(&infix)))
    }

    pub fn lookup(&self, theme: &str, file: &[u8]) -> io::Result<Lookup> {
        let file = path(file)?;
        if file.as_os_str().is_empty() || file.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a relative filename",
            ));
        }
        // The overwhelmingly common case needs only one metadata lookup.
        for mut dir in self.candidates(theme) {
            dir.push(&file);
            if dir.try_exists()? {
                return Ok(Lookup {
                    found: dir.into(),
                    tried: vec![],
                });
            }
        }
        let tried = self
            .candidates(theme)
            .filter(|dir| dir.is_dir())
            .map(|dir| dir.join(&file).into())
            .collect();
        Ok(Lookup {
            found: Name::default(),
            tried,
        })
    }

    pub fn files(&self, theme: &str, directory: &[u8]) -> io::Result<Vec<Name>> {
        let directory = path(directory)?;
        if directory.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a relative folder",
            ));
        }
        let mut found = HashSet::new();
        let mut visited = HashSet::new();
        let mut files = Vec::new();
        for base in self.candidates(theme) {
            let dir = base.join(&directory);
            if !visited.insert(dir.clone()) || !dir.is_dir() {
                continue;
            }
            // Native directory order, depth-first. Include directories and
            // deduplicate by basename even across different subfolders.
            let mut stack = vec![fs::read_dir(dir)?];
            while let Some(entries) = stack.last_mut() {
                let Some(entry) = entries.next() else {
                    stack.pop();
                    continue;
                };
                let entry = entry?;
                if found.insert(entry.file_name()) {
                    files.push(entry.path().into());
                }
                if entry.file_type()?.is_dir() {
                    stack.push(fs::read_dir(entry.path())?);
                }
            }
        }
        Ok(files)
    }
}

pub fn read_file(file: &[u8]) -> io::Result<Vec<u8>> {
    let file = path(file)?;
    if !file.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    fs::read(file)
}

#[cfg(all(test, windows, target_env = "gnu"))]
#[test]
fn mingw_folder_and_media_paths_preserve_the_original_utf8_buffer() {
    for name in [
        r"C:\Songs\Zoë\🎤.avi",
        r"\\share\曲",
        "C:Å",
        "fonts/a.ttf",
        "",
    ] {
        let bytes = name.as_bytes().to_vec();
        let storage = bytes.as_ptr();
        let converted = narrow(Name { bytes }).unwrap();
        assert_eq!(converted, name.as_bytes());
        assert_eq!(converted.as_ptr(), storage);
        assert_eq!(from_narrow(name.as_bytes()).unwrap(), Path::new(name));
    }
    for bytes in [b"\x81".as_slice(), b"\xed\xa0\x80", b"\xf0\x9f\x8e"] {
        let error = narrow(Name {
            bytes: bytes.to_vec(),
        })
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            from_narrow(bytes).unwrap_err().to_string()
        );
        assert_eq!(
            error.to_string(),
            "filesystem error: Cannot convert character sequence: Invalid or incomplete multibyte or wide character"
        );
    }
}

#[test]
fn native_graphics_files_have_one_terminator_and_preserve_path_bytes() {
    #[cfg(unix)]
    assert_eq!(
        graphics_file(b"font-\xff.ttf".as_slice())
            .unwrap()
            .as_bytes(),
        b"font-\xff.ttf"
    );
    #[cfg(any(not(windows), target_env = "gnu"))]
    {
        let path = "art/長い名前.svg";
        assert_eq!(
            graphics_file(path.as_bytes()).unwrap().as_bytes(),
            path.as_bytes()
        );
    }
    let font = graphics_file(b"font name.ttf".to_vec()).unwrap();
    assert_eq!(font.as_bytes_with_nul(), b"font name.ttf\0");
    assert_eq!(
        graphics_file(b"broken\0.svg".as_slice())
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
}

#[cfg(any(test, feature = "webserver"))]
pub(crate) fn theme_leaf(path: &str) -> io::Result<&str> {
    // filesystem::path::filename keeps an empty last component after a
    // separator. On Windows the drive prefix is separate from the name.
    #[cfg(windows)]
    let path = match Path::new(path).components().next() {
        Some(std::path::Component::Prefix(prefix)) => &path[prefix.as_os_str().len()..],
        _ => path,
    };
    path.rsplit(std::path::is_separator)
        .next()
        .filter(|leaf| !leaf.is_empty())
        .ok_or_else(|| io::Error::other("findFile expects a filename."))
}

#[test]
fn theme_leaf_keeps_the_native_filename_and_empty_path_diagnostic() {
    assert_eq!(theme_leaf("cover.png").unwrap(), "cover.png");
    assert_eq!(theme_leaf("default/Sång.svg").unwrap(), "Sång.svg");
    for path in ["", "default/"] {
        assert_eq!(
            theme_leaf(path).unwrap_err().to_string(),
            "findFile expects a filename."
        );
    }
    #[cfg(windows)]
    {
        assert_eq!(theme_leaf(r"C:\art\title.svg").unwrap(), "title.svg");
        assert_eq!(theme_leaf("C:title.svg").unwrap(), "title.svg");
    }
    #[cfg(unix)]
    assert_eq!(theme_leaf(r"art\title.svg").unwrap(), r"art\title.svg");
}
