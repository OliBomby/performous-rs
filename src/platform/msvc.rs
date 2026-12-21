//! Windows filesystem byte strings used by configuration files and logs.
//! Use the CRT's UTF-8 mode when set, otherwise follow the Win32 file APIs.
use std::{borrow::Cow, io, ptr};
use windows_sys::Win32::{
    Foundation::{ERROR_INVALID_FLAGS, ERROR_NO_UNICODE_TRANSLATION},
    Globalization::{CP_ACP, CP_OEMCP, CP_UTF8, MB_ERR_INVALID_CHARS, WC_NO_BEST_FIT_CHARS},
};

fn page() -> u32 {
    // SAFETY: Both queries read the active CRT or process settings.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn ___lc_codepage_func() -> u32;
    }
    #[allow(unsafe_code)]
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn AreFileApisANSI() -> i32;
    }
    if ___lc_codepage_func() == CP_UTF8 {
        CP_UTF8
    } else if AreFileApisANSI() != 0 {
        CP_ACP
    } else {
        CP_OEMCP
    }
}

pub(crate) fn path_bytes(bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    decode(page(), bytes)
}

pub(crate) fn narrow_bytes(bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    encode(page(), bytes)
}

fn unmappable() -> io::Error {
    io::Error::from_raw_os_error(ERROR_NO_UNICODE_TRANSLATION as i32)
}

fn length(n: usize) -> io::Result<i32> {
    i32::try_from(n).map_err(|_| io::ErrorKind::InvalidInput.into())
}

// Query the required size in output units. Use initialized storage for the
// second call, also handling a shorter conversion if the active page changes.
fn convert<T: Default + Clone>(
    mut call: impl FnMut(*mut T, i32) -> io::Result<i32>,
) -> io::Result<Vec<T>> {
    let count = call(ptr::null_mut(), 0)?;
    if count <= 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![T::default(); count as usize];
    let written = call(buffer.as_mut_ptr(), count)?;
    if written <= 0 {
        return Err(io::Error::last_os_error());
    }
    buffer.truncate(written as usize);
    Ok(buffer)
}

fn decode(page: u32, bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    let len = length(bytes.len())?;
    if page == CP_UTF8 || bytes.is_empty() {
        std::str::from_utf8(bytes).map_err(|_| unmappable())?;
        return Ok(Cow::Borrowed(bytes));
    }

    // SAFETY: The input length is in bytes including embedded NULs.
    // convert supplies either a null query or exactly capacity u16s.
    // The API borrows both buffers for this call only.
    #[allow(unsafe_code)]
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn MultiByteToWideChar(
            page: u32,
            flags: u32,
            input: *const u8,
            len: i32,
            output: *mut u16,
            capacity: i32,
        ) -> i32;
    }
    let wide = convert(|out, size| {
        Ok(MultiByteToWideChar(
            page,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            len,
            out,
            size,
        ))
    })?;
    let text = String::from_utf16(&wide).map_err(|_| unmappable())?;
    Ok(Cow::Owned(text.into_bytes()))
}

fn encode(page: u32, bytes: &[u8]) -> io::Result<Cow<'_, [u8]>> {
    length(bytes.len())?;
    let text = std::str::from_utf8(bytes).map_err(|_| unmappable())?;
    if page == CP_UTF8 || bytes.is_empty() {
        return Ok(Cow::Borrowed(bytes));
    }

    // SAFETY: The input remains live for both calls, with its exact
    // length in 16-bit units. convert bounds the output in bytes. The
    // optional substitution flag points to one live Win32 BOOL.
    #[allow(unsafe_code)]
    #[link(name = "kernel32")]
    unsafe extern "system" {
        safe fn WideCharToMultiByte(
            page: u32,
            flags: u32,
            input: *const u16,
            len: i32,
            output: *mut u8,
            capacity: i32,
            replacement: *const u8,
            used: Option<&mut i32>,
        ) -> i32;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let len = length(wide.len())?;
    let result = convert(|out, size| {
        let write = |flags, used: Option<&mut i32>| {
            WideCharToMultiByte(
                page,
                flags,
                wide.as_ptr(),
                len,
                out,
                size,
                ptr::null(),
                used,
            )
        };
        let mut replaced = 0;
        let written = write(WC_NO_BEST_FIT_CHARS, Some(&mut replaced));
        let error = (written == 0).then(io::Error::last_os_error);
        if replaced != 0 {
            return Err(unmappable());
        }
        // Some active code pages do not support the strict flag.
        match error {
            Some(e) if e.raw_os_error() == Some(ERROR_INVALID_FLAGS as i32) => Ok(write(0, None)),
            Some(e) => Err(e),
            None => Ok(written),
        }
    })?;
    Ok(Cow::Owned(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_file_api_round_trips_native_names() {
        let path = br"C:\Music\song.txt";
        let native = narrow_bytes(path).unwrap();
        assert_eq!(path_bytes(&native).unwrap().as_ref(), path);
    }

    #[test]
    fn unicode_paths_preserve_embedded_nuls_without_substitution() {
        for s in ["", "c:\\Music\\Zoë", "\\\\Server\\雪\0𐀀"] {
            assert_eq!(
                decode(CP_UTF8, s.as_bytes()).unwrap().as_ref(),
                s.as_bytes()
            );
            assert_eq!(
                encode(CP_UTF8, s.as_bytes()).unwrap().as_ref(),
                s.as_bytes()
            );
        }
        assert!(decode(CP_UTF8, b"\xff").is_err());
        assert!(encode(CP_UTF8, b"\xc0\x80").is_err());
    }

    #[test]
    fn legacy_paths_reject_best_fit_and_unmapped_characters() {
        let path = "Artist\0Café\\€";
        let bytes = b"Artist\0Caf\xe9\\\x80";
        assert_eq!(decode(1252, bytes).unwrap().as_ref(), path.as_bytes());
        assert_eq!(encode(1252, path.as_bytes()).unwrap().as_ref(), bytes);
        assert!(encode(1252, "雪".as_bytes()).is_err());
        assert!(encode(1252, "Ａ".as_bytes()).is_err());
    }

    #[test]
    fn empty_paths_do_not_require_a_code_page_conversion() {
        for page in [CP_ACP, CP_OEMCP, CP_UTF8] {
            assert!(encode(page, b"").unwrap().is_empty());
            assert!(decode(page, b"").unwrap().is_empty());
        }
    }
}
