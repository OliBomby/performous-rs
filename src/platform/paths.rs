//! Folder menu navigation and Windows browser sorting. The native
//! filesystem exposes trailing separators and "." as separate steps.

use std::path::Path;

pub(crate) fn folder_parent(path: &Path) -> std::io::Result<&Path> {
    let path = path.as_os_str().as_encoded_bytes();
    #[cfg(unix)]
    let bytes = parent(path, 0, |b| b == b'/');
    #[cfg(windows)]
    let bytes = {
        let path = std::str::from_utf8(path).map_err(std::io::Error::other)?;
        #[cfg(performous_libcxx)]
        let result = libcxx_parent(path);
        #[cfg(all(target_env = "gnu", not(performous_libcxx)))]
        let result = mingw_parent(path);
        #[cfg(all(not(target_env = "gnu"), not(performous_libcxx)))]
        let result = msvc_parent(path);
        result
    };
    crate::library::native_path(bytes)
}

#[cfg(any(test, unix, all(windows, target_env = "gnu", not(performous_libcxx))))]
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
#[cfg(any(test, all(windows, target_env = "gnu", not(performous_libcxx))))]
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

#[cfg(any(test, all(windows, target_env = "gnu", not(performous_libcxx))))]
fn mingw_parent(path: &str) -> &[u8] {
    parent(path.as_bytes(), drive_len(path), |b| {
        matches!(b, b'/' | b'\\')
    })
}

// MSVC treats only A: through Z: (in either case) as drive names.
// A UNC server or device prefix is a root name in its original spelling.
// Keep offsets in UTF-8 bytes for slicing, including non-ASCII servers.
#[cfg(any(test, all(windows, not(target_env = "gnu"))))]
fn msvc_root(path: &str) -> usize {
    windows_root(path, true)
}

#[cfg(any(test, all(windows, any(not(target_env = "gnu"), performous_libcxx))))]
fn windows_root(path: &str, device_names: bool) -> usize {
    let bytes = path.as_bytes();
    if matches!(bytes, [b'a'..=b'z' | b'A'..=b'Z', b':', ..]) {
        return 2;
    }
    let slash = |i| matches!(bytes.get(i), Some(b'/' | b'\\'));
    if bytes.len() < 3 || !slash(0) {
        return 0;
    }
    let device = (slash(1) && matches!(bytes[2], b'?' | b'.')) || &bytes[1..3] == b"??";
    if device_names && device && slash(3) && !slash(4) {
        return 3;
    }
    if slash(1) && !slash(2) {
        return 2 + path[2..].find(['/', '\\']).unwrap_or(path.len() - 2);
    }
    0
}

#[cfg(any(test, all(windows, not(target_env = "gnu"))))]
fn msvc_parent(path: &str) -> &[u8] {
    windows_parent(path, msvc_root(path))
}

#[cfg(any(test, all(windows, any(not(target_env = "gnu"), performous_libcxx))))]
fn windows_parent(path: &str, root: usize) -> &[u8] {
    let sep = ['/', '\\'];
    let relative = path[root..].trim_start_matches(sep);
    let root_end = path.len() - relative.len();
    let directory = relative.rsplit_once(sep).map_or("", |(dir, _)| dir);
    &path.as_bytes()[..root_end + directory.trim_end_matches(sep).len()]
}

// LLVM treats drive letters and server names as roots. A single leading
// separator followed by ?? does not start a device namespace here.
#[cfg(any(test, all(windows, performous_libcxx)))]
pub(crate) fn libcxx_root(path: &str) -> usize {
    windows_root(path, false)
}

#[cfg(any(test, all(windows, performous_libcxx)))]
fn libcxx_parent(path: &str) -> &[u8] {
    let len = libcxx_root(path);
    let parent = windows_parent(path, len);
    // When parsing backwards libc++ first consumes a trailing drive
    // letter. This also applies to a server name ending in a drive prefix.
    if len >= 4
        && parent.len() > len
        && parent[..len].ends_with(b":")
        && parent[len - 2].is_ascii_alphabetic()
        && parent[len..].iter().all(|c| matches!(c, b'/' | b'\\'))
        && parent.len() < path.len()
    {
        return &parent[..len];
    }
    parent
}

#[cfg(any(test, all(windows, performous_libcxx)))]
fn libcxx_join(base: &str, file: &str) -> String {
    let sep = ['/', '\\'];
    let (drive, tail) = file.split_at(libcxx_root(file));
    let (root, path) = base.split_at(libcxx_root(base));
    if drive.len() > 2 || (!drive.is_empty() && (tail.starts_with(sep) || drive != root)) {
        return file.to_owned();
    }
    if tail.starts_with(sep) {
        return format!("{root}{tail}");
    }
    let mut joined = base.to_owned();
    if (!path.is_empty() && !path.ends_with(sep)) || (path.is_empty() && root.len() > 2) {
        joined.push('\\');
    }
    joined.push_str(tail);
    joined
}

#[cfg(all(windows, performous_libcxx))]
pub(crate) fn libcxx_media_base(root: &[u8]) -> std::io::Result<std::borrow::Cow<'_, str>> {
    use std::io::{Error, ErrorKind};
    let text = std::str::from_utf8(root).map_err(|e| Error::new(ErrorKind::InvalidInput, e))?;
    let len = libcxx_root(text);
    if len > 2 || (len != 0 && text[len..].starts_with(['/', '\\'])) {
        return Ok(text.into());
    }
    let cwd = std::env::current_dir()?;
    let cwd = cwd
        .to_str()
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "Invalid working directory"))?;
    Ok(libcxx_join(cwd, text).into())
}

// The chart helper combines a drive-relative hint with the base's root
// directory and relative components separately. Only this operation
// collapses the root separators to the first one.
#[cfg(any(test, all(windows, performous_libcxx)))]
pub(crate) fn libcxx_media_path(base: &str, hint: &str) -> std::path::PathBuf {
    let (drive, tail) = hint.split_at(libcxx_root(hint));
    let sep = ['/', '\\'];
    if drive.is_empty() || tail.starts_with(sep) {
        return libcxx_join(base, hint).into();
    }
    let path = &base[libcxx_root(base)..];
    let slash = if path.starts_with(sep) {
        &path[..1]
    } else {
        ""
    };
    let folder = libcxx_join(&libcxx_join(drive, slash), path.trim_start_matches(sep));
    libcxx_join(&folder, tail).into()
}
#[cfg(windows)]
pub(crate) fn order<'a>(
    folders: impl ExactSizeIterator<Item = Option<&'a [u8]>>,
) -> Result<Vec<usize>, String> {
    #[cfg(performous_libcxx)]
    return order_by(folders, libcxx_root);
    #[cfg(all(target_env = "gnu", not(performous_libcxx)))]
    return order_by(folders, drive_len);
    #[cfg(not(target_env = "gnu"))]
    order_by(folders, msvc_root)
}

// Build one flat buffer for the sort. Each comparison inspects just two
// slices and does not have to decode a filename or allocate a path.
#[cfg(any(test, windows))]
fn order_by<'a>(
    folders: impl ExactSizeIterator<Item = Option<&'a [u8]>>,
    root: fn(&str) -> usize,
) -> Result<Vec<usize>, String> {
    let mut paths = Vec::new();
    let mut ranks = Vec::with_capacity(folders.len());
    for (i, folder) in folders.enumerate() {
        let start = paths.len();
        if let Some(bytes) = folder {
            append(
                std::str::from_utf8(bytes).map_err(|e| e.to_string())?,
                &mut paths,
                root,
            );
        }
        ranks.push((start..paths.len(), i));
    }
    ranks.sort_by_key(|(range, _)| &paths[range.clone()]);
    Ok(ranks.into_iter().map(|(_, i)| i).collect())
}

#[cfg(any(test, windows))]
fn append(path: &str, output: &mut Vec<u16>, root: fn(&str) -> usize) {
    // Compare the drive first, then the root flag and each component.
    // A final separator adds an empty component.
    let (drive, relative) = path.split_at(root(path));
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
#[cfg(all(windows, target_env = "gnu", not(performous_libcxx)))]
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
#[cfg(any(test, all(windows, target_env = "gnu", not(performous_libcxx))))]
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
    let order = order_by(names.iter().map(|name| Some(name.as_bytes())), drive_len).unwrap();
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
            folder_parent(Path::new(input))
                .unwrap()
                .as_os_str()
                .as_encoded_bytes(),
            expected.as_bytes(),
            "{input}"
        );
    }
    assert_eq!(
        folder_parent(crate::library::native_path(b"/songs/\xff/set").unwrap())
            .unwrap()
            .as_os_str()
            .as_encoded_bytes(),
        b"/songs/\xff"
    );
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
        #[cfg(all(windows, target_env = "gnu", not(performous_libcxx)))]
        assert_eq!(
            folder_parent(Path::new(input))
                .unwrap()
                .as_os_str()
                .as_encoded_bytes(),
            expected.as_bytes()
        );
    }
    let names = ["C:a", "C:/a", "/:/a", "/a", "//share", "Å:a", "🎶:a"];
    let indices = order_by(names.iter().map(|name| Some(name.as_bytes())), drive_len).unwrap();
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

#[test]
fn msvc_folder_steps_preserve_the_entire_root() {
    for (path, expected) in [
        ("", ""),
        ("1:file", ""),
        ("Z:relative", "Z:"),
        ("c:/\\song", "c:/\\"),
        ("///song", "///"),
        ("//server", "//server"),
        ("//server/share", "//server/"),
        ("//server//share/.", "//server//share"),
        ("//楽曲/歌//", "//楽曲/歌"),
        (r"\\?\C:\Music", r"\\?\C:"),
        (r"\\.\COM1", r"\\.\"),
        (r"\??\path", r"\??\"),
        (r"\??\\path", r"\??"),
        ("//a//", "//a//"),
    ] {
        assert_eq!(msvc_parent(path), expected.as_bytes(), "{path:?}");
    }
}

#[test]
fn msvc_compares_root_names_before_components() {
    let names = [
        Some("//server/share"),
        Some("C:/music"),
        Some("C:music"),
        Some("C:\\music"),
        Some("1:music"),
        Some(r"\\server\share"),
        Some("/local"),
        Some("//server"),
        Some("//server/share/"),
        Some("⛄:music"),
        None,
        Some("z"),
        Some("C:music/"),
    ];
    let indices = order_by(
        names.into_iter().map(|name| name.map(str::as_bytes)),
        msvc_root,
    )
    .unwrap();
    assert_eq!(indices, [10, 4, 11, 9, 6, 7, 0, 8, 2, 12, 1, 3, 5]);
}

#[test]
fn libcxx_windows_folders_keep_network_and_drive_roots() {
    for (path, expected) in [
        ("", ""),
        ("1:file", ""),
        ("Z:relative", "Z:"),
        ("c:/\\song", "c:/\\"),
        ("///song", "///"),
        ("//server", "//server"),
        ("//server/share", "//server/"),
        ("//楽曲/歌//", "//楽曲/歌"),
        (r"\??\path", r"\??"),
        ("//B:/song", "//B:"),
        ("//serverB:/song", "//serverB:"),
        ("//B:/", "//B:/"),
    ] {
        assert_eq!(libcxx_parent(path), expected.as_bytes(), "{path:?}");
        #[cfg(all(windows, performous_libcxx))]
        assert_eq!(
            folder_parent(Path::new(path))
                .unwrap()
                .as_os_str()
                .as_encoded_bytes(),
            expected.as_bytes()
        );
    }
    let names = ["C:a", "C:/a", "/:/a", "/a", "//share", "Å:a", "🎶:a"];
    let indices = order_by(names.iter().map(|name| Some(name.as_bytes())), libcxx_root).unwrap();
    assert_eq!(indices, [5, 6, 2, 3, 4, 0, 1]);
}

#[test]
fn libcxx_windows_media_retains_network_shares_and_relative_components() {
    for (base, hint, expected) in [
        ("D:/曲/", "C:film.avi", "C:/曲/film.avi"),
        ("D:/曲/", r"\\share\wall.jpg", r"\\share\wall.jpg"),
        (r"\\share\music", "/art.jpg", r"\\share/art.jpg"),
        (r"\\share\music", r"C:track.ogg", r"C:\music\track.ogg"),
        ("D:/曲/", "Å:track.ogg", "D:/曲/Å:track.ogg"),
        ("D:/曲/", "a/../track.ogg", "D:/曲/a/../track.ogg"),
    ] {
        assert_eq!(libcxx_media_path(base, hint).to_str(), Some(expected));
    }
}
