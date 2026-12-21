//! Preserve byte-oriented console output and give redirected streams
//! the original, unsplit line, including embedded NULs.
use std::{ffi::c_void, marker::PhantomData, ptr::NonNull};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::Console::{CONSOLE_SCREEN_BUFFER_INFO, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE},
};

#[repr(transparent)]
#[derive(Clone, Copy)]
struct Output(NonNull<c_void>);

type Scope<'a> = PhantomData<fn(&'a ()) -> &'a ()>;
#[repr(transparent)]
struct Data<'a>(*const u8, Scope<'a>);
#[repr(transparent)]
struct Count<'a>(u32, Scope<'a>);
#[repr(transparent)]
struct Synchronous(*mut c_void);

fn with_bytes(bytes: &[u8], write: impl for<'a> FnOnce(Data<'a>, Count<'a>)) {
    // The original console writer converts size_t to DWORD.
    write(
        Data(bytes.as_ptr(), PhantomData),
        Count(bytes.len() as u32, PhantomData),
    );
}

// SAFETY: the OS lends stdout and stderr. These synchronous writes accept
// only paired data and lengths, have no OVERLAPPED or reserved storage,
// and borrow the line only until the call returns.
#[allow(unsafe_code)]
#[link(name = "kernel32")]
unsafe extern "system" {
    safe fn GetStdHandle(kind: u32) -> Option<Output>;
    safe fn GetConsoleScreenBufferInfo(
        handle: Output,
        info: &mut CONSOLE_SCREEN_BUFFER_INFO,
    ) -> i32;
    safe fn SetConsoleTextAttribute(handle: Output, color: u16) -> i32;
    safe fn WriteConsoleA<'a>(
        handle: Output,
        data: Data<'a>,
        len: Count<'a>,
        written: &mut u32,
        reserved: Synchronous,
    ) -> i32;
    safe fn WriteFile<'a>(
        handle: Output,
        data: Data<'a>,
        len: Count<'a>,
        written: &mut u32,
        overlapped: Synchronous,
    ) -> i32;
}

pub(super) fn write_console(error: bool, color: u16, line: &[u8], begin: usize, end: usize) {
    let Some(label) = line.get(begin..end) else {
        return;
    };
    let Some(out) = GetStdHandle(if error {
        STD_ERROR_HANDLE
    } else {
        STD_OUTPUT_HANDLE
    }) else {
        return;
    };
    if out.0.as_ptr() == INVALID_HANDLE_VALUE {
        return;
    }
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    let mut written = 0;
    if GetConsoleScreenBufferInfo(out, &mut info) == 0 {
        with_bytes(line, |bytes, len| {
            WriteFile(
                out,
                bytes,
                len,
                &mut written,
                Synchronous(std::ptr::null_mut()),
            );
        });
        return;
    }
    let mut print = |part: &[u8]| {
        if !part.is_empty() {
            with_bytes(part, |bytes, len| {
                WriteConsoleA(
                    out,
                    bytes,
                    len,
                    &mut written,
                    Synchronous(std::ptr::null_mut()),
                );
            });
        }
    };
    print(&line[..begin]);
    SetConsoleTextAttribute(out, (info.wAttributes & 0xfff0) | color);
    print(label);
    SetConsoleTextAttribute(out, info.wAttributes);
    print(&line[end..]);
}

pub(super) mod crt;

// The command-line diagnostic stream bypasses capture and retries
// partial writes. Regular log records above keep their single write.
fn write_all(out: Output, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        let mut written = 0;
        with_bytes(bytes, |data, len| {
            if WriteFile(
                out,
                data,
                len,
                &mut written,
                Synchronous(std::ptr::null_mut()),
            ) == 0
            {
                written = 0;
            }
        });
        if written == 0 {
            break;
        }
        bytes = &bytes[written as usize..];
    }
}
