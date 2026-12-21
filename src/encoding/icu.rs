//! ICU converters keep state. Each thread owns its own converters and
//! retries a complete conversion when the first buffer is too short.
use super::{Mapping, fill};
use crate::icu::{
    BUFFER_OVERFLOW, Capacity, Input, Output, diagnostic, input, with_buffer, with_input,
};
use abistr::CStrPtr;
use std::{
    cell::RefCell, collections::HashMap, ffi::c_void, marker::PhantomData, ptr::NonNull, rc::Rc,
};

#[repr(transparent)]
struct Owned(NonNull<c_void>);
#[repr(transparent)]
struct Borrowed<'a>(NonNull<c_void>, PhantomData<&'a mut Owned>);
#[repr(transparent)]
struct DefaultBreaks(*mut c_void);

// SAFETY: ICU returns a new opaque handle or null. close consumes that
// handle. Conversion borrows it exclusively on the opening thread.
// Each pointer is paired with the length of the very same slice. ICU
// does not retain those buffers. Locale IDs are terminated, and a null
// iterator requests ICU's default title word boundaries.
#[allow(unsafe_code)]
unsafe extern "C" {
    #[link_name = concat!("ucnv_open", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn open(name: CStrPtr<'_>, status: &mut i32) -> Option<Owned>;
    #[link_name = concat!("ucnv_close", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn close(converter: Owned);
    #[link_name = concat!("ucnv_toUChars", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn convert<'a, 'b>(
        converter: Borrowed<'_>,
        out: Output<'a, u16>,
        capacity: Capacity<'a>,
        text: Input<'b, u8>,
        length: Capacity<'b>,
        status: &mut i32,
    ) -> i32;
    #[link_name = concat!("u_strToLower", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn lower<'a, 'b>(
        out: Output<'a, u16>,
        capacity: Capacity<'a>,
        text: Input<'b, u16>,
        length: Capacity<'b>,
        locale: CStrPtr<'_>,
        status: &mut i32,
    ) -> i32;
    #[link_name = concat!("u_strToUpper", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn upper<'a, 'b>(
        out: Output<'a, u16>,
        capacity: Capacity<'a>,
        text: Input<'b, u16>,
        length: Capacity<'b>,
        locale: CStrPtr<'_>,
        status: &mut i32,
    ) -> i32;
    #[link_name = concat!("u_strToTitle", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn title<'a, 'b>(
        out: Output<'a, u16>,
        capacity: Capacity<'a>,
        text: Input<'b, u16>,
        length: Capacity<'b>,
        breaks: DefaultBreaks,
        locale: CStrPtr<'_>,
        status: &mut i32,
    ) -> i32;
    #[link_name = concat!("u_strCaseCompare", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn compare<'a, 'b>(
        left: Input<'a, u16>,
        left_len: Capacity<'a>,
        right: Input<'b, u16>,
        right_len: Capacity<'b>,
        options: u32,
        status: &mut i32,
    ) -> i32;
}

fn check(status: i32) -> Result<(), String> {
    if status <= 0 {
        return Ok(());
    }
    Err(format!("unicode/error: {status}: {}", diagnostic(status)))
}

struct Converter(Option<Owned>);

impl Drop for Converter {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            close(handle);
        }
    }
}

impl Converter {
    fn borrow(&mut self) -> Borrowed<'_> {
        Borrowed(self.0.as_mut().expect("open converter").0, PhantomData)
    }

    fn cached(name: &str) -> Result<Rc<RefCell<Self>>, String> {
        thread_local! {
            static CACHE: RefCell<HashMap<String, Rc<RefCell<Converter>>>> = RefCell::default();
        }
        CACHE.with_borrow_mut(|cache| {
            if let Some(converter) = cache.get(name) {
                return Ok(Rc::clone(converter));
            }
            let mut status = 0;
            let converter = Self(open(input(name).as_c_str().into(), &mut status));
            check(status)?;
            if converter.0.is_none() {
                return Err("unicode/error: Missing ICU converter".into());
            }
            let converter = Rc::new(RefCell::new(converter));
            cache.insert(name.to_owned(), Rc::clone(&converter));
            Ok(converter)
        })
    }
}

pub(super) fn legacy(bytes: &[u8], charset: &str) -> Result<Vec<u16>, String> {
    let source = Converter::cached(charset)?;
    let mut converter = source.borrow_mut();
    fill(bytes.len(), |dest| {
        let mut status = 0;
        let size = with_input(bytes, |text, length| {
            with_buffer(dest, |out, capacity| {
                convert(converter.borrow(), out, capacity, text, length, &mut status)
            })
        })?;
        if status > 0 && status != BUFFER_OVERFLOW {
            // The previous bridge sent exception.what() as a C string.
            let prefix = bytes.split(|&b| b == 0).next().unwrap_or_default();
            let mut message = format!(
                "Couldn't convert string: {}",
                String::from_utf8_lossy(prefix)
            );
            if prefix.len() == bytes.len() {
                message.push_str(&format!(
                    " to UTF-8. Error: {status}: {}",
                    diagnostic(status)
                ));
            }
            return Err(message);
        }
        usize::try_from(size).map_err(|_| crate::icu::TOO_LONG.into())
    })
}

pub(super) fn map(bytes: &[u16], mapping: Mapping, locale: &str) -> Result<Vec<u16>, String> {
    let locale = input(locale);
    let id = locale.as_c_str().into();
    fill(bytes.len(), |dest| {
        let mut status = 0;
        let size = with_input(bytes, |text, length| {
            with_buffer(dest, |out, capacity| match mapping {
                Mapping::Lower => lower(out, capacity, text, length, id, &mut status),
                Mapping::Upper => upper(out, capacity, text, length, id, &mut status),
                Mapping::Title => title(
                    out,
                    capacity,
                    text,
                    length,
                    DefaultBreaks(std::ptr::null_mut()),
                    id,
                    &mut status,
                ),
                _ => -1,
            })
        })?;
        if status != BUFFER_OVERFLOW {
            check(status)?;
        }
        usize::try_from(size).map_err(|_| "Invalid case mapping".into())
    })
}

pub(super) fn folded_equal(left: &[u16], right: &[u16]) -> Result<bool, String> {
    let mut status = 0;
    let diff = with_input(left, |a, m| {
        with_input(right, |b, n| Ok(compare(a, m, b, n, 0, &mut status)))
    })?;
    check(status)?;
    Ok(diff == 0)
}

// Used by the native text compatibility checks. A mixed paragraph
// has a distinct ICU direction even when its first strong run is LTR.
#[cfg(feature = "native-tests")]
pub(super) fn paragraph(text: &[u16]) -> Result<super::Paragraph, String> {
    #[repr(transparent)]
    struct Bidi(NonNull<c_void>);
    #[repr(transparent)]
    struct View<'a>(NonNull<c_void>, PhantomData<&'a mut Bidi>);
    #[repr(transparent)]
    struct DefaultLevels(*mut u8);

    // SAFETY: ICU borrows the text until close. The paragraph is opened,
    // read and closed within the input scope. Null selects default levels.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        #[link_name = concat!("ubidi_open", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn create() -> Option<Bidi>;
        #[link_name = concat!("ubidi_setPara", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn set<'a>(
            bidi: View<'_>,
            text: Input<'a, u16>,
            len: Capacity<'a>,
            level: u8,
            levels: DefaultLevels,
            status: &mut i32,
        );
        #[link_name = concat!("ubidi_getDirection", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn direction(bidi: View<'_>) -> i32;
        #[link_name = concat!("ubidi_close", env!("PERFORMOUS_ICU_SUFFIX"))]
        safe fn release(bidi: Bidi);
    }
    impl Bidi {
        fn view(&mut self) -> View<'_> {
            View(self.0, PhantomData)
        }
    }
    with_input(text, |text, len| {
        const DEFAULT_LTR: u8 = 0xfe;
        let mut status = 0;
        let mut bidi = create().ok_or("Missing ICU paragraph")?;
        set(
            bidi.view(),
            text,
            len,
            DEFAULT_LTR,
            DefaultLevels(std::ptr::null_mut()),
            &mut status,
        );
        let direction = if status > 0 {
            0
        } else {
            direction(bidi.view())
        };
        release(bidi);
        Ok(super::Paragraph {
            direction,
            error: status.max(0),
            name: if status > 0 {
                diagnostic(status).into()
            } else {
                String::new()
            },
        })
    })
}
