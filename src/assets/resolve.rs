//! Resolve the longest existing prefix of each resource directory. A missing
//! tail is still a valid search root, even before a theme is installed.
use super::{Name, path};
use std::collections::HashSet;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

fn existing(input: &Path) -> io::Result<Option<PathBuf>> {
    match dunce::canonicalize(input) {
        Ok(real) => Ok(Some(real)),
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

fn resolve(input: &Path) -> io::Result<PathBuf> {
    if input.as_os_str().is_empty() {
        return Ok(PathBuf::new());
    }
    if let Some(real) = existing(input)? {
        return Ok(real);
    }

    // Follow links before interpreting ".." in the missing portion. For
    // a relative name without an existing prefix, keep the result relative.
    let mut prefix = PathBuf::new();
    let mut output = PathBuf::new();
    let mut missing = false;
    let mut directory = false;
    for part in input.components() {
        if !missing {
            prefix.push(part);
            if let Some(real) = existing(&prefix)? {
                output = real;
                continue;
            }
            missing = true;
        }
        directory = part == Component::ParentDir;
        if directory {
            if output.file_name().is_some() {
                output.pop();
            } else if !output.has_root() {
                output.push("..");
            }
        } else {
            output.push(part);
        }
    }

    let raw = input.as_os_str().as_encoded_bytes();
    let separator = |b: u8| std::path::is_separator(char::from(b));
    let trailing = separator(raw[raw.len() - 1])
        || (raw.len() >= 2 && raw.ends_with(b".") && separator(raw[raw.len() - 2]));
    if output.as_os_str().is_empty() {
        output.push(".");
    } else if output.file_name().is_some() && (directory || trailing) {
        output.push("");
    }
    Ok(output)
}

pub fn resolve_roots(directories: Vec<Name>) -> io::Result<Vec<Name>> {
    let mut seen = HashSet::with_capacity(directories.len());
    let mut ordered = Vec::with_capacity(directories.len());
    for candidate in directories {
        let root = resolve(&path(&candidate.bytes)?)?;
        // Unlike Path equality the native set distinguishes a missing
        // directory with a trailing separator from one without it.
        if seen.insert(root.as_os_str().to_owned()) {
            ordered.push(root.into());
        }
    }
    Ok(ordered)
}

fn relative(target: &Path, parent: &Path) -> PathBuf {
    if target.is_absolute() != parent.is_absolute() {
        return PathBuf::new();
    }
    let mut dst = target.components();
    let mut base = parent.components();
    while let Some(component) = base.clone().next() {
        if dst.clone().next() != Some(component) {
            break;
        }
        dst.next();
        base.next();
    }
    let mut result = PathBuf::new();
    for component in base {
        if !matches!(component, Component::Normal(_)) {
            return PathBuf::new();
        }
        result.push("..");
    }
    let suffix = dst.as_path();
    if !suffix.as_os_str().is_empty() {
        result.push(suffix);
        // Components::as_path drops a trailing separator. Preserve the
        // directory marker when the missing suffix originally had one.
        if target
            .as_os_str()
            .as_encoded_bytes()
            .last()
            .is_some_and(|c| std::path::is_separator(char::from(*c)))
        {
            result.push("");
        }
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

pub(crate) fn relative_name(path: &Path, base: &Path) -> io::Result<PathBuf> {
    Ok(relative(&resolve(path)?, &resolve(base)?))
}

/// Filenames appear as supplied in diagnostics. Inside the installation
/// show the top-level directory too, but leave the base itself absolute.
pub fn display_path(input: &[u8], base: &[u8]) -> io::Result<Name> {
    if input.is_empty() {
        return Ok(Name {
            bytes: b"<blank>".to_vec(),
        });
    }
    let path_name = path(input)?;
    let base = path(base)?;
    let has_parent = path_name
        .parent()
        .is_some_and(|p| !p.as_os_str().is_empty())
        || input
            .iter()
            .any(|b| std::path::is_separator(char::from(*b)));
    let target = if has_parent {
        resolve(&path_name)?
    } else {
        path_name
    };
    let result = if !base.as_os_str().is_empty()
        && target.as_os_str() != base.as_os_str()
        && target.starts_with(&base)
    {
        // A missing component followed by ".." can leave a newly
        // resolvable file. Native relative() resolves that path again.
        relative(&resolve(&target)?, base.parent().unwrap_or(Path::new("")))
    } else {
        target
    };
    Ok(result.into())
}
