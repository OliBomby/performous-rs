use crate::icu::{Capacity, Input, Output, diagnostic, input, with_buffer, with_input};
use abistr::CStrPtr;
use std::{ffi::c_void, marker::PhantomData, ptr::NonNull, sync::RwLock};

#[repr(i32)]
#[derive(Clone, Copy, PartialEq)]
enum Strength {
    Primary = 0,
    Secondary = 1,
    Tertiary = 2,
}

struct Orders {
    search: String,
    sort: String,
    strength: Strength,
}
static REVISION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "webserver")]
pub(crate) fn revision() -> usize {
    REVISION.load(std::sync::atomic::Ordering::Acquire)
}

static ORDERS: RwLock<Option<Orders>> = RwLock::new(None);

pub(crate) fn publish(search: &str, sort: &str) -> Result<(), String> {
    // Don't change either order if ICU rejects the second one.
    let _search = Collator::open(search, Strength::Primary)?;
    let _sort = Collator::open(sort, Strength::Secondary)?;
    *ORDERS.write().unwrap_or_else(|e| e.into_inner()) = Some(Orders {
        search: search.into(),
        sort: sort.into(),
        strength: Strength::Secondary,
    });
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
    Ok(())
}

pub(crate) fn set_strength(sensitive: bool) {
    if let Some(orders) = ORDERS.write().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let strength = if sensitive {
            Strength::Tertiary
        } else {
            Strength::Secondary
        };
        if strength != orders.strength {
            orders.strength = strength;
            REVISION.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
    }
}

#[repr(transparent)]
struct Owned(NonNull<c_void>);
#[repr(transparent)]
struct Borrowed<'a>(NonNull<c_void>, PhantomData<&'a Collator>);

// SAFETY: ICU returns a fresh handle or null. Setting strength requires
// exclusive ownership, and sort keys borrow both slices for one call.
#[allow(unsafe_code)]
unsafe extern "C" {
    #[link_name = concat!("ucol_open", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn open(locale: CStrPtr<'_>, status: &mut i32) -> Option<Owned>;
    #[link_name = concat!("ucol_close", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn close(collator: Owned);
    #[link_name = concat!("ucol_setStrength", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn strength(collator: Borrowed<'_>, value: Strength);
    #[link_name = concat!("ucol_getSortKey", env!("PERFORMOUS_ICU_SUFFIX"))]
    safe fn key<'a, 'b>(
        collator: Borrowed<'_>,
        text: Input<'a, u16>,
        len: Capacity<'a>,
        out: Output<'b>,
        capacity: Capacity<'b>,
    ) -> i32;
}

struct Collator(Option<Owned>);
impl Drop for Collator {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            close(handle);
        }
    }
}

impl Collator {
    fn open(locale: &str, value: Strength) -> Result<Self, String> {
        let mut status = 0;
        let result = Self(open(input(locale).as_c_str().into(), &mut status));
        if status > 0 || result.0.is_none() {
            return Err(format!(
                "Unable to create search collator. error: {status}: {}",
                diagnostic(status)
            ));
        }
        strength(result.borrow(), value);
        Ok(result)
    }

    fn borrow(&self) -> Borrowed<'_> {
        Borrowed(self.0.as_ref().expect("open collator").0, PhantomData)
    }
}

pub(crate) struct ArtistCollator(Collator);
pub(crate) fn copy_collator() -> Result<ArtistCollator, String> {
    const ERROR: &str = "unicode/error: Cannot copy song list collator";
    let orders = ORDERS.read().unwrap_or_else(|e| e.into_inner());
    let (locale, strength) = orders
        .as_ref()
        .map_or(("root", Strength::Secondary), |order| {
            (order.sort.as_str(), order.strength)
        });
    Collator::open(locale, strength)
        .map(ArtistCollator)
        .map_err(|_| ERROR.into())
}
impl ArtistCollator {
    pub(crate) fn artist_key(&self, text: &[u16], bytes: &mut [u8]) -> Result<i32, String> {
        with_input(text, |text, len| {
            with_buffer(bytes, |out, capacity| {
                key(self.0.borrow(), text, len, out, capacity)
            })
        })
        .map_err(|_| "unicode/error: Sorting comparison error in CmpByField<std::string> ".into())
    }
}

/// One ICU handle and UTF-16 scratch buffer per sort. ICU terminates each
/// field with zero, so a secondary field cannot outweigh accents in the first.
pub(crate) struct SortKeys {
    collator: Option<ArtistCollator>,
    text: Vec<u16>,
}

impl SortKeys {
    pub(crate) fn new() -> Self {
        Self {
            collator: copy_collator().ok(),
            text: Vec::new(),
        }
    }

    pub(crate) fn append(&mut self, out: &mut Vec<u8>, field: &[u8]) {
        let start = out.len();
        if let Some(collator) = &self.collator
            && let Ok(text) = std::str::from_utf8(field)
        {
            self.text.clear();
            self.text.extend(text.encode_utf16());
            out.resize(start + field.len() + 16, 0);
            while let Ok(size) = collator.artist_key(&self.text, &mut out[start..]) {
                if size <= 0 {
                    break;
                }
                let end = start + size as usize;
                if end <= out.len() {
                    out.truncate(end);
                    return;
                }
                out.resize(end, 0);
            }
            out.truncate(start);
        }
        // Keep arbitrary native bytes sortable even if ICU cannot encode them.
        out.extend_from_slice(field);
        out.push(0);
    }
}

#[repr(transparent)]
struct IteratorHandle(NonNull<c_void>);
#[repr(transparent)]
struct Cursor<'a>(NonNull<c_void>, PhantomData<&'a mut IteratorHandle>);
impl IteratorHandle {
    fn cursor(&mut self) -> Cursor<'_> {
        Cursor(self.0, PhantomData)
    }
}
#[repr(transparent)]
struct NoBreaks(*mut c_void);

// The iterator refers to the allocations, never the Vec headers. Its only
// owner closes it before dropping the collator or either UTF-16 allocation.
pub(crate) struct Search {
    handle: Option<IteratorHandle>,
    order: Collator,
    term: Vec<u16>,
    candidate: Vec<u16>,
    failed: bool,
}
impl Drop for Search {
    fn drop(&mut self) {
        self.reset();
    }
}

impl Search {
    pub(crate) fn new(term: Vec<u16>) -> Result<Self, String> {
        let orders = ORDERS.read().unwrap_or_else(|e| e.into_inner());
        let locale = &orders.as_ref().ok_or("Missing ICU collator")?.search;
        Ok(Self {
            handle: None,
            order: Collator::open(locale, Strength::Primary)?,
            term,
            candidate: Vec::new(),
            failed: false,
        })
    }

    fn reset(&mut self) {
        // SAFETY: taking the handle transfers sole ownership to ICU.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            #[link_name = concat!("usearch_close", env!("PERFORMOUS_ICU_SUFFIX"))]
            safe fn close_search(search: IteratorHandle);
        }
        if let Some(handle) = self.handle.take() {
            close_search(handle);
        }
    }

    pub(crate) fn matches(&mut self, candidate: Vec<u16>) -> Result<bool, String> {
        // SAFETY: only this operation can open or update a cursor. ICU
        // retains the ranges until replacement or close. Keep the old
        // and new text alive together even when setText fails.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            #[link_name = concat!("usearch_openFromCollator", env!("PERFORMOUS_ICU_SUFFIX"))]
            safe fn begin<'a, 'b>(
                term: Input<'a, u16>,
                term_len: Capacity<'a>,
                text: Input<'b, u16>,
                len: Capacity<'b>,
                order: Borrowed<'_>,
                boundaries: NoBreaks,
                status: &mut i32,
            ) -> Option<IteratorHandle>;
            #[link_name = concat!("usearch_setText", env!("PERFORMOUS_ICU_SUFFIX"))]
            safe fn set_text<'a>(
                cursor: Cursor<'_>,
                text: Input<'a, u16>,
                len: Capacity<'a>,
                status: &mut i32,
            );
            #[link_name = concat!("usearch_first", env!("PERFORMOUS_ICU_SUFFIX"))]
            safe fn first(cursor: Cursor<'_>, status: &mut i32) -> i32;
        }

        if self.failed {
            return Ok(false);
        }
        let mut status = 0;
        with_input(&candidate, |text, len| {
            if let Some(handle) = &mut self.handle {
                set_text(handle.cursor(), text, len, &mut status);
            } else {
                self.handle = with_input(&self.term, |term, term_len| {
                    Ok(begin(
                        term,
                        term_len,
                        text,
                        len,
                        self.order.borrow(),
                        NoBreaks(std::ptr::null_mut()),
                        &mut status,
                    ))
                })?;
            }
            Ok(())
        })?;
        if status > 0 || self.handle.is_none() {
            self.reset();
            self.failed = true;
            return Ok(false);
        }
        self.candidate = candidate;
        let found = first(
            self.handle.as_mut().expect("open search").cursor(),
            &mut status,
        );
        self.failed = status > 0;
        Ok(found != -1)
    }
}
