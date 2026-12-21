//! Prepare the ICU locale ID and its two collation orders. ICU may
//! rewrite keywords already in the ID, including their order.
use abistr::CStrPtr;
use std::{ffi::CString, marker::PhantomData};

const BUFFER_OVERFLOW: i32 = 15;
const TOO_LONG: &str = "unicode/error: Text too long";

fn input(value: &str) -> CString {
    // The native API sees only the prefix through the first terminator.
    CString::new(value.split('\0').next().unwrap_or_default()).expect("no interior NUL")
}

fn text(mut bytes: Vec<u8>, size: i32) -> Result<String, String> {
    let len = usize::try_from(size).map_err(|_| TOO_LONG)?;
    if len > bytes.len() {
        return Err(TOO_LONG.into());
    }
    bytes.truncate(len);
    String::from_utf8(bytes).map_err(|_| "data for rust::String is not utf-8".into())
}

pub(super) fn select_locale(key: &str) -> Result<String, String> {
    let name = input(key);
    let extra: usize = env!("PERFORMOUS_ICU_CAPACITY")
        .parse()
        .expect("ICU header constant");
    let mut buffer = vec![0; key.len().checked_add(extra).ok_or(TOO_LONG)?];
    let mut status = 0;
    let mut size = api::canonicalize(&name, &mut buffer, &mut status)?;
    if status == BUFFER_OVERFLOW {
        buffer.resize(usize::try_from(size).map_err(|_| TOO_LONG)? + 1, 0);
        status = 0;
        size = api::canonicalize(&name, &mut buffer, &mut status)?;
    }
    if status > 0 {
        return Err(format!(
            "unicode/error: {status}: {}",
            api::diagnostic(status)
        ));
    }
    text(buffer, size)
}

pub(super) fn order(locale: &str, keyword: &str) -> Result<String, String> {
    let mut buffer = locale.as_bytes().to_vec();
    buffer.resize(
        locale.len() + c"@collation=".to_bytes_with_nul().len() + keyword.len(),
        0,
    );
    let mut status = 0;
    let size = api::collation(&input(keyword), &mut buffer, &mut status)?;
    if status > 0 {
        let operation = if keyword == "standard" {
            "sorting"
        } else {
            "search"
        };
        return Err(format!(
            "Error {status} creating {operation} locale: {}",
            api::diagnostic(status)
        ));
    }
    text(buffer, size)
}

mod api {
    use super::*;
    use std::ffi::CStr;

    // The pointer and length have the same invariant lifetime. The
    // higher-ranked callback keeps each pair together and prevents any
    // borrow from escaping the synchronous ICU call.
    type Scope<'a> = PhantomData<fn(&'a ()) -> &'a ()>;
    #[repr(transparent)]
    struct Output<'a>(*mut u8, Scope<'a>);
    #[repr(transparent)]
    struct Capacity<'a>(i32, Scope<'a>);

    fn with_buffer(
        bytes: &mut [u8],
        call: impl for<'a> FnOnce(Output<'a>, Capacity<'a>) -> i32,
    ) -> Result<i32, String> {
        let len = i32::try_from(bytes.len()).map_err(|_| TOO_LONG)?;
        Ok(call(
            Output(bytes.as_mut_ptr(), PhantomData),
            Capacity(len, PhantomData),
        ))
    }

    // SAFETY: ICU borrows the terminated inputs and writes only within
    // the supplied capacity. setKeywordValue requires an existing
    // terminated ID. u_errorName returns a static library string.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        #[link_name = concat!("uloc_canonicalize", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn normalize<'a>(
            name: CStrPtr<'_>,
            out: Output<'a>,
            capacity: Capacity<'a>,
            status: &mut i32,
        ) -> i32;
        #[link_name = concat!("uloc_setKeywordValue", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn set_keyword<'a>(
            key: CStrPtr<'_>,
            value: CStrPtr<'_>,
            out: Output<'a>,
            capacity: Capacity<'a>,
            status: &mut i32,
        ) -> i32;
        #[link_name = concat!("u_errorName", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn error_name(status: i32) -> CStrPtr<'static>;
    }

    pub(super) fn canonicalize(
        name: &CStr,
        bytes: &mut [u8],
        status: &mut i32,
    ) -> Result<i32, String> {
        with_buffer(bytes, |out, capacity| {
            normalize(name.into(), out, capacity, status)
        })
    }

    pub(super) fn collation(
        value: &CStr,
        bytes: &mut [u8],
        status: &mut i32,
    ) -> Result<i32, String> {
        assert_eq!(bytes.last(), Some(&0));
        with_buffer(bytes, |out, capacity| {
            set_keyword(c"collation".into(), value.into(), out, capacity, status)
        })
    }

    pub(super) fn diagnostic(status: i32) -> &'static str {
        error_name(status)
            .to_str()
            .expect("ICU error names are ASCII")
    }
}
