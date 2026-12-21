//! The CRT descriptor changed by _dup2 is distinct from a Win32 standard
//! handle. Keep a second descriptor until every native writer is done.
use super::{Data, Output, Scope};
use abistr::CStrPtr;
use std::{
    ffi::c_void,
    io::PipeWriter,
    marker::PhantomData,
    os::windows::io::{AsHandle, BorrowedHandle, IntoRawHandle},
    ptr::NonNull,
};

#[repr(u32)]
enum Channel {
    Stdout = 1,
    Stderr = 2,
}
#[repr(transparent)]
#[derive(Clone, Copy)]
struct Stream(NonNull<c_void>);
#[repr(transparent)]
struct Destination(i32);
#[repr(transparent)]
struct Source<'a>(i32, PhantomData<&'a Descriptor>);
#[repr(transparent)]
struct Length<'a>(usize, Scope<'a>);
#[repr(usize)]
enum Unit {
    Byte = 1,
}

// SAFETY: the CRT supplies the two standard FILE objects. No stream
// pointer escapes this module. The startup call only reopens unconnected
// streams, and fwrite takes one-byte elements from a scoped slice.
// _dup and _open_osfhandle return new descriptors. Only the guard that
// owns one may close it. _dup2 leaves its source open.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn __acrt_iob_func(index: Channel) -> Option<Stream>;
    safe fn _fileno(stream: Stream) -> i32;
    safe fn freopen_s(
        out: &mut Option<Stream>,
        name: CStrPtr<'_>,
        mode: CStrPtr<'_>,
        stream: Stream,
    ) -> i32;
    safe fn fwrite<'a>(data: Data<'a>, unit: Unit, size: Length<'a>, stream: Stream) -> usize;
    safe fn fflush(stream: Stream) -> i32;
    safe fn _dup(source: Destination) -> i32;
    safe fn _dup2(source: Source<'_>, dest: Destination) -> i32;
    safe fn _get_osfhandle(source: Source<'_>) -> isize;
    safe fn _close(source: Source<'_>) -> i32;
    safe fn _open_osfhandle(handle: BorrowedHandle<'_>, flags: i32) -> i32;
}

pub(crate) fn connect_console(attached: bool) {
    for channel in [Channel::Stdout, Channel::Stderr] {
        let Some(stream) = __acrt_iob_func(channel) else {
            continue;
        };
        if _fileno(stream) >= 0 {
            continue;
        }
        let mut opened = None;
        if !attached || freopen_s(&mut opened, c"CONOUT$".into(), c"w".into(), stream) != 0 {
            freopen_s(&mut opened, c"NUL".into(), c"w".into(), stream);
        }
    }
}

pub(crate) fn print(error: bool, bytes: &[u8]) {
    let Some(stream) = __acrt_iob_func(if error {
        Channel::Stderr
    } else {
        Channel::Stdout
    }) else {
        return;
    };
    if !bytes.is_empty() {
        fwrite(
            Data(bytes.as_ptr(), PhantomData),
            Unit::Byte,
            Length(bytes.len(), PhantomData),
            stream,
        );
    }
    fflush(stream);
}

fn stderr() -> Option<Destination> {
    let fd = _fileno(__acrt_iob_func(Channel::Stderr)?);
    (fd >= 0).then_some(Destination(fd))
}

struct Descriptor(i32);
impl Descriptor {
    fn new(raw: i32) -> Option<Self> {
        (raw >= 0).then(|| Self(raw))
    }

    fn source(&self) -> Source<'_> {
        Source(self.0, PhantomData)
    }

    fn pipe(writer: &PipeWriter) -> Option<Self> {
        let copy = writer.as_handle().try_clone_to_owned().ok()?;
        let fd = Self::new(_open_osfhandle(
            copy.as_handle(),
            libc::O_BINARY | libc::O_WRONLY,
        ))?;
        // Only a successful open transfers ownership of this duplicate.
        let _ = copy.into_raw_handle();
        Some(fd)
    }
}
impl Drop for Descriptor {
    fn drop(&mut self) {
        _close(self.source());
    }
}

pub(in crate::logging) struct InstalledStderr {
    saved: Descriptor,
    destination: Destination,
}

impl InstalledStderr {
    pub(in crate::logging) fn available() -> bool {
        stderr().is_some()
    }

    pub(in crate::logging) fn install(writer: &PipeWriter) -> Option<Self> {
        let destination = stderr()?;
        let saved = Descriptor::new(_dup(Destination(destination.0)))?;
        let pipe = Descriptor::pipe(writer)?;
        if _dup2(pipe.source(), Destination(destination.0)) != 0 {
            return None;
        }
        #[cfg(feature = "native-tests")]
        crate::logging::native::attach_test_console(saved.0);
        Some(Self { saved, destination })
    }

    pub(in crate::logging) fn diagnostic(&self, bytes: &[u8]) {
        let handle = _get_osfhandle(self.saved.source());
        if let Some(output) = NonNull::new(handle as *mut c_void) {
            super::write_all(Output(output), bytes);
        }
    }
}

impl Drop for InstalledStderr {
    fn drop(&mut self) {
        #[cfg(feature = "native-tests")]
        crate::logging::native::detach_test_console();
        _dup2(self.saved.source(), Destination(self.destination.0));
    }
}
