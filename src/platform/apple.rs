//! Preserve Core Foundation's URL path spelling and the first language
//! in the app's preferences. Only Create/Copy results carry a release.
use std::{ffi::c_void, marker::PhantomData, ptr::NonNull};

enum Bundle {}
enum Url {}
enum Text {}
enum Value {}
#[repr(transparent)]
struct Owned<T>(NonNull<c_void>, PhantomData<T>);
#[repr(transparent)]
struct Ref<'a, T>(NonNull<c_void>, PhantomData<&'a T>);

impl<T> Copy for Ref<'_, T> {}
impl<T> Clone for Ref<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Owned<T> {
    fn borrow(&self) -> Ref<'_, T> {
        Ref(self.0, PhantomData)
    }
}
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        #[repr(transparent)]
        struct Release(NonNull<c_void>);
        // SAFETY: only the unique owner can transfer its release here.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            safe fn CFRelease(value: Release);
        }
        CFRelease(Release(self.0));
    }
}

#[repr(u32)]
enum Encoding {
    Utf8 = 0x0800_0100,
}
#[repr(transparent)]
struct DefaultAllocator(*const c_void);
#[repr(transparent)]
struct Key(*const std::ffi::c_char);

// SAFETY: Create and Copy return a retained reference or null. Get
// results borrow the main bundle or a live array. Only checked CFString
// values are passed to the string functions.
#[allow(unsafe_code)]
#[cfg_attr(target_os = "macos", link(name = "CoreFoundation", kind = "framework"))]
unsafe extern "C" {
    safe fn CFBundleGetMainBundle() -> Option<Ref<'static, Bundle>>;
    safe fn CFBundleCopyResourcesDirectoryURL(bundle: Ref<'_, Bundle>) -> Option<Owned<Url>>;
    safe fn CFURLCopyAbsoluteURL(url: Ref<'_, Url>) -> Option<Owned<Url>>;
    safe fn CFURLCopyPath(url: Ref<'_, Url>) -> Option<Owned<Text>>;
    safe static kCFPreferencesCurrentApplication: Ref<'static, Text>;
    safe fn CFStringCreateWithCString(
        allocator: DefaultAllocator,
        value: Key,
        encoding: Encoding,
    ) -> Option<Owned<Text>>;
    safe fn CFPreferencesCopyAppValue(
        key: Ref<'_, Text>,
        app: Ref<'_, Text>,
    ) -> Option<Owned<Value>>;
    safe fn CFGetTypeID(value: Ref<'_, Value>) -> usize;
    safe fn CFArrayGetTypeID() -> usize;
    safe fn CFStringGetTypeID() -> usize;
    safe fn CFStringGetLength(value: Ref<'_, Text>) -> isize;
    safe fn CFStringGetMaximumSizeForEncoding(len: isize, encoding: Encoding) -> isize;
}

fn utf8(value: Ref<'_, Text>) -> Option<String> {
    #[repr(transparent)]
    struct Buffer(*mut u8);
    // SAFETY: the length includes the terminator and matches the live
    // allocation passed to this synchronous conversion.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn CFStringGetCString(
            value: Ref<'_, Text>,
            bytes: Buffer,
            len: isize,
            encoding: Encoding,
        ) -> u8;
    }
    let len = CFStringGetLength(value);
    let capacity = CFStringGetMaximumSizeForEncoding(len, Encoding::Utf8);
    if capacity <= 0 {
        return None;
    }
    let size = capacity.checked_add(1)?;
    let mut bytes = vec![0; size as usize];
    if CFStringGetCString(value, Buffer(bytes.as_mut_ptr()), size, Encoding::Utf8) == 0 {
        return None;
    }
    bytes.truncate(bytes.iter().position(|&b| b == 0)?);
    String::from_utf8(bytes).ok()
}

pub(crate) fn bundle_resources() -> Option<String> {
    let bundle = CFBundleGetMainBundle()?;
    let directory = CFBundleCopyResourcesDirectoryURL(bundle)?;
    let absolute = CFURLCopyAbsoluteURL(directory.borrow())?;
    // CFURLCopyFileSystemPath would decode percent escapes here.
    let path = CFURLCopyPath(absolute.borrow())?;
    utf8(path.borrow())
}

pub(crate) fn preferred_language() -> Option<String> {
    // SAFETY: both calls are guarded by the CFArray type check. The
    // borrowed first element never outlives the copied preference.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn CFArrayGetCount(value: Ref<'_, Value>) -> isize;
        safe fn CFArrayGetValueAtIndex<'a>(
            value: Ref<'a, Value>,
            index: isize,
        ) -> Option<Ref<'a, Value>>;
    }
    let key = CFStringCreateWithCString(
        DefaultAllocator(std::ptr::null()),
        Key(c"AppleLanguages".as_ptr()),
        Encoding::Utf8,
    )?;
    let value = CFPreferencesCopyAppValue(key.borrow(), kCFPreferencesCurrentApplication)?;
    if CFGetTypeID(value.borrow()) != CFArrayGetTypeID() || CFArrayGetCount(value.borrow()) == 0 {
        return None;
    }
    let first = CFArrayGetValueAtIndex(value.borrow(), 0)?;
    if CFGetTypeID(first) != CFStringGetTypeID() {
        return None;
    }
    utf8(Ref(first.0, PhantomData))
}
