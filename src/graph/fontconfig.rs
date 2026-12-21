//! Fontconfig owns the database. The startup thread holds one reference
//! while it registers files and switches the process default.
use std::{
    ffi::{CStr, c_int, c_void},
    marker::PhantomData,
    ptr::NonNull,
};

/// An owned FcConfig reference, created only by FcInitLoadConfig.
#[repr(transparent)]
struct Owned(NonNull<c_void>);

#[repr(transparent)]
struct Borrowed<'a>(NonNull<c_void>, PhantomData<&'a mut Owned>);

#[repr(transparent)]
struct Filename<'a>(*const u8, PhantomData<&'a CStr>);

impl<'a> From<&'a CStr> for Filename<'a> {
    fn from(file: &'a CStr) -> Self {
        Self(file.as_ptr().cast(), PhantomData)
    }
}

// SAFETY: These private pointer-sized types represent the C parameters.
// A null result maps to None. Each non-null reference is consumed once
// by FcConfigDestroy. The borrows end at the call and the add operation
// reads a terminated string. SetCurrent takes its own reference. FcBool
// is a C int. CMake supplies the desktop's selected Fontconfig library.
#[allow(unsafe_code)]
#[cfg_attr(not(performous_desktop), link(name = "fontconfig"))]
unsafe extern "C" {
    safe fn FcInitLoadConfig() -> Option<Owned>;
    safe fn FcConfigDestroy(config: Owned);
    safe fn FcConfigAppFontAddFile(config: Borrowed<'_>, file: Filename<'_>) -> c_int;
    safe fn FcConfigBuildFonts(config: Borrowed<'_>) -> c_int;
    safe fn FcConfigSetCurrent(config: Borrowed<'_>) -> c_int;
}

pub(super) struct Config(Option<Owned>);

impl Config {
    pub(super) fn load() -> Option<Self> {
        FcInitLoadConfig().map(|reference| Self(Some(reference)))
    }

    fn borrow(&mut self) -> Borrowed<'_> {
        let handle = self.0.as_mut().expect("reference held until drop");
        Borrowed(handle.0, PhantomData)
    }

    pub(super) fn add_font(&mut self, file: &CStr) -> bool {
        FcConfigAppFontAddFile(self.borrow(), file.into()) == 1
    }

    pub(super) fn build_fonts(&mut self) -> bool {
        FcConfigBuildFonts(self.borrow()) != 0
    }

    pub(super) fn use_fonts(&mut self) {
        let _ = FcConfigSetCurrent(self.borrow());
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        if let Some(reference) = self.0.take() {
            FcConfigDestroy(reference);
        }
    }
}

#[test]
fn rejected_font_does_not_prevent_registering_a_bundled_face() {
    let mut config = Config::load().unwrap();
    assert!(!config.add_font(c"data/config/schema.xml"));
    assert!(config.add_font(c"data/fonts/FreeSans.ttf"));
    assert!(config.build_fonts());
}
