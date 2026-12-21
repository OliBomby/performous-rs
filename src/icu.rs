//! ICU buffers are always borrowed for the duration of a single call.
//! The caller owns any returned text and the converter that produced it.
use abistr::CStrPtr;
use std::{ffi::CString, marker::PhantomData};

pub(crate) const BUFFER_OVERFLOW: i32 = 15;
pub(crate) const TOO_LONG: &str = "unicode/error: Text too long";

pub(crate) fn input(value: &str) -> CString {
    // The native API sees only the prefix through the first terminator.
    CString::new(value.split('\0').next().unwrap_or_default()).expect("no interior NUL")
}

// The pointer and length have the same invariant lifetime. The
// higher-ranked callback keeps each pair together and prevents any
// borrow from escaping the synchronous ICU call.
type Scope<'a> = PhantomData<fn(&'a ()) -> &'a ()>;
#[repr(transparent)]
pub(crate) struct Output<'a, T = u8>(*mut T, Scope<'a>);
#[repr(transparent)]
pub(crate) struct Capacity<'a>(i32, Scope<'a>);

pub(crate) fn with_buffer<T>(
    bytes: &mut [T],
    call: impl for<'a> FnOnce(Output<'a, T>, Capacity<'a>) -> i32,
) -> Result<i32, String> {
    let len = i32::try_from(bytes.len()).map_err(|_| TOO_LONG)?;
    Ok(call(
        Output(bytes.as_mut_ptr(), PhantomData),
        Capacity(len, PhantomData),
    ))
}

#[repr(transparent)]
pub(crate) struct Input<'a, T>(*const T, Scope<'a>);

pub(crate) fn with_input<T, R>(
    bytes: &[T],
    call: impl for<'a> FnOnce(Input<'a, T>, Capacity<'a>) -> Result<R, String>,
) -> Result<R, String> {
    let len = i32::try_from(bytes.len()).map_err(|_| TOO_LONG)?;
    call(
        Input(bytes.as_ptr(), PhantomData),
        Capacity(len, PhantomData),
    )
}

// SAFETY: u_errorName maps a status to a static ICU error string.
#[allow(unsafe_code)]
unsafe extern "C" {
    #[link_name = concat!("u_errorName", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn error_name(status: i32) -> CStrPtr<'static>;
}
pub(crate) fn diagnostic(status: i32) -> &'static str {
    error_name(status)
        .to_str()
        .expect("ICU error names are ASCII")
}
