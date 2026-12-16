//! Folder menu navigation and Windows browser sorting. The native
//! filesystem exposes trailing separators and "." as separate steps.

pub(crate) fn folder_parent(path: &[u8]) -> std::io::Result<Vec<u8>> {
    #[cfg(unix)]
    return Ok(parent(path, 0, |b| b == b'/').to_vec());
    #[cfg(all(windows, target_env = "gnu"))]
    {
        let path = std::str::from_utf8(path).map_err(std::io::Error::other)?;
        Ok(mingw_parent(path).to_vec())
    }
    #[cfg(all(windows, not(target_env = "gnu")))]
    crate::logging::ffi::parent_path(path).map_err(std::io::Error::other)
}

#[cfg(any(test, unix, all(windows, target_env = "gnu")))]
fn parent(path: &[u8], drive: usize, separator: impl Fn(u8) -> bool) -> &[u8] {
    let relative = &path[drive..];
    let Some(last) = relative.iter().rposition(|&b| separator(b)) else {
        return &path[..drive];
    };
    if let Some(end) = relative[..last].iter().rposition(|&b| !separator(b)) {
        &path[..=drive + end]
    } else if last + 1 == relative.len() {
        path
    } else {
        &path[..=drive]
    }
}

// MinGW recognizes a single non-separator UTF-16 unit followed by ':'.
// Return the byte length so the menu can borrow the original spelling.
#[cfg(any(test, all(windows, target_env = "gnu")))]
pub(crate) fn drive_len(path: &str) -> usize {
    let Some(first) = path.chars().next() else {
        return 0;
    };
    if first.len_utf16() == 1
        && !matches!(first, '/' | '\\')
        && path.as_bytes().get(first.len_utf8()) == Some(&b':')
    {
        first.len_utf8() + 1
    } else {
        0
    }
}

#[cfg(any(test, all(windows, target_env = "gnu")))]
fn mingw_parent(path: &str) -> &[u8] {
    parent(path.as_bytes(), drive_len(path), |b| {
        matches!(b, b'/' | b'\\')
    })
}

// Build one flat buffer for the sort. Each comparison inspects just two
// slices and does not have to decode a filename or allocate a path.
#[cfg(any(test, all(windows, target_env = "gnu")))]
pub(crate) fn order<'a>(
    folders: impl ExactSizeIterator<Item = Option<&'a [u8]>>,
) -> Result<Vec<usize>, String> {
    let mut paths = Vec::new();
    let mut ranks = Vec::with_capacity(folders.len());
    for (i, folder) in folders.enumerate() {
        let start = paths.len();
        if let Some(bytes) = folder {
            append(
                std::str::from_utf8(bytes).map_err(|e| e.to_string())?,
                &mut paths,
            );
        }
        ranks.push((start..paths.len(), i));
    }
    ranks.sort_by_key(|(range, _)| &paths[range.clone()]);
    Ok(ranks.into_iter().map(|(_, i)| i).collect())
}

#[cfg(any(test, all(windows, target_env = "gnu")))]
fn append(path: &str, output: &mut Vec<u16>) {
    // Compare the drive first, then the root flag and each component.
    // A final separator adds an empty component.
    let (drive, relative) = path.split_at(drive_len(path));
    output.extend(drive.encode_utf16());
    let mut units = relative.encode_utf16().peekable();
    output.push(0);
    let separator = |unit: u16| unit == b'/' as u16 || unit == b'\\' as u16;
    output.push(u16::from(units.peek().copied().is_some_and(separator)));
    let mut between = true;
    for unit in units {
        if separator(unit) {
            if !between {
                output.push(0);
            }
            between = true;
        } else {
            output.push(unit);
            between = false;
        }
    }
}

// The MinGW filesystem treats any leading separators without a drive
// as one root directory on the current drive when making a base absolute.
// Already absolute folders keep their original slashes and dot components.
#[cfg(all(windows, target_env = "gnu"))]
pub(crate) fn media_base(root: &[u8]) -> std::io::Result<std::borrow::Cow<'_, str>> {
    use std::io::{Error, ErrorKind};
    let text = std::str::from_utf8(root).map_err(|e| Error::new(ErrorKind::InvalidInput, e))?;
    let sep = ['/', '\\'];
    let drive = drive_len(text);
    if drive != 0 && text[drive..].starts_with(sep) {
        return Ok(text.into());
    }
    let tail = text.trim_start_matches(sep);
    let absolute = if tail.len() != text.len() {
        std::path::absolute(format!("\\{tail}"))?
    } else {
        std::path::absolute(text)?
    };
    String::from_utf8(absolute.into_os_string().into_encoded_bytes())
        .map(std::borrow::Cow::Owned)
        .map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

// Reproduce the two-argument absolute() used for chart media. A rooted
// hint inherits only the drive. A drive-relative hint inherits the rest
// of the base directory, including its original spelling.
#[cfg(any(test, all(windows, target_env = "gnu")))]
pub(crate) fn media_path(base: &str, hint: &str) -> std::path::PathBuf {
    let (drive, relative) = hint.split_at(drive_len(hint));
    let (root, directory) = base.split_at(drive_len(base));
    let sep = ['/', '\\'];
    if relative.starts_with(sep) {
        if drive.is_empty() {
            return format!("{root}{hint}").into();
        }
        return hint.into();
    }
    let mut path = String::with_capacity(base.len() + hint.len() + 1);
    if drive.is_empty() {
        path.push_str(base);
    } else {
        path.push_str(drive);
        if directory.starts_with(sep) {
            path.push_str(&directory[..1]);
        }
        path.push_str(directory.trim_start_matches(sep));
    }
    if !path.ends_with(sep) {
        path.push('\\');
    }
    path.push_str(relative);
    path.into()
}

#[test]
fn mingw_paths_keep_native_drive_separator_and_surrogate_order() {
    // Captured with stable_sort and path::compare in the Windows build.
    let names = [
        "",
        "a",
        "a/",
        "a//",
        "a\\",
        "a.",
        "a/b",
        "a\\b",
        "a//b",
        "a//.",
        "/",
        "//",
        "/a",
        "\\a",
        "//a",
        "//server/share",
        "\\\\server\\share",
        "c:",
        "c:/",
        "C:/",
        "C:",
        "C:rel",
        "C:\\abs",
        "C:/abs",
        "C:/abs/",
        "Z:/x",
        "z:/a",
        "1:/a",
        "\\\\?\\C:\\abs",
        "//?/C:/abs",
        "\\\\.\\COM1",
        "//./COM1",
        "a/𐀀",
        "a/\u{e000}",
        "a/€",
    ];
    let order = order(names.iter().map(|name| Some(name.as_bytes()))).unwrap();
    assert_eq!(
        order,
        [
            0, 1, 2, 3, 4, 9, 6, 7, 8, 34, 32, 33, 5, 10, 11, 30, 31, 28, 29, 12, 13, 14, 15, 16,
            27, 20, 21, 19, 22, 23, 24, 25, 17, 18, 26
        ]
    );
}

#[cfg(unix)]
#[test]
fn folder_parent_keeps_the_lexical_directory_and_root() {
    for (input, expected) in [
        ("", ""),
        ("abc", ""),
        ("abc/", "abc"),
        ("abc//", "abc"),
        ("/", "/"),
        ("//", "//"),
        ("//abc", "/"),
        ("//abc///def", "//abc"),
        ("///b", "/"),
        ("/a//b", "/a"),
        ("a/./b", "a/."),
        ("a/../b", "a/.."),
        ("/a/..", "/a"),
        ("./dir", "."),
    ] {
        assert_eq!(
            folder_parent(input.as_bytes()).unwrap(),
            expected.as_bytes(),
            "{input}"
        );
    }
    assert_eq!(folder_parent(b"/songs/\xff/set").unwrap(), b"/songs/\xff");
}

#[test]
fn mingw_folder_steps_and_sorting_use_the_same_drive_boundary() {
    for (input, expected) in [
        ("C:", "C:"),
        ("C:a", "C:"),
        ("C:/a", "C:/"),
        ("C://", "C://"),
        ("C://a", "C:/"),
        ("//share", "/"),
        (r"\\server\share", r"\\server"),
        ("a///.", "a"),
        ("Å:a", "Å:"),
        ("🎶:a", ""),
        ("/:/a", "/:"),
    ] {
        assert_eq!(mingw_parent(input), expected.as_bytes(), "{input}");
        #[cfg(all(windows, target_env = "gnu"))]
        assert_eq!(
            folder_parent(input.as_bytes()).unwrap(),
            expected.as_bytes()
        );
    }
    let names = ["C:a", "C:/a", "/:/a", "/a", "//share", "Å:a", "🎶:a"];
    let indices = order(names.iter().map(|name| Some(name.as_bytes()))).unwrap();
    assert_eq!(indices, [6, 2, 3, 4, 0, 1, 5]);
}

#[test]
fn mingw_media_preserves_the_lexical_base_and_relative_hint() {
    for (base, hint, expected) in [
        ("D:/曲/", "C:film.avi", "C:/曲/film.avi"),
        (r"C:\\Mix//", r"D:clip.avi", r"D:\Mix//clip.avi"),
        (r"C:\\Mix//", r".\clip.avi", r"C:\\Mix//.\clip.avi"),
        (r"C:\Music", r"\\share\clip.avi", r"C:\\share\clip.avi"),
        (r"C:\Music", r"Q:\img\art.jpg", r"Q:\img\art.jpg"),
        (r"C:\Music", "Å:art.png", r"Å:\Music\art.png"),
        (r"C:\Music", "🎵:art.png", r"C:\Music\🎵:art.png"),
    ] {
        assert_eq!(media_path(base, hint).to_str(), Some(expected));
    }
}
