//! Windows desktop startup. Keep the CRT text streams separate from the
//! Win32 console attachment. A launcher may already have redirected them.
use abistr::CStrPtr;
use windows_sys::{
    Win32::{
        Globalization::{LOCALE_SISO639LANGNAME, LOCALE_SISO3166CTRYNAME, LOCALE_USER_DEFAULT},
        System::Console::ATTACH_PARENT_PROCESS,
        UI::Shell::{FOLDERID_RoamingAppData, KF_FLAG_CREATE},
    },
    core::GUID,
};

#[repr(u32)]
enum LocaleField {
    Language = LOCALE_SISO639LANGNAME,
    Country = LOCALE_SISO3166CTRYNAME,
}
#[repr(i32)]
enum Length {
    Buffer = 16,
}

// SAFETY: the two ISO fields are returned as NUL-terminated ANSI strings.
// The declared buffer holds exactly the only permitted length. The
// console APIs take only a process identifier or no arguments.
#[allow(unsafe_code)]
#[link(name = "kernel32")]
unsafe extern "system" {
    safe fn GetLocaleInfoA(
        locale: u32,
        field: LocaleField,
        out: &mut [u8; 16],
        size: Length,
    ) -> i32;
    safe fn AttachConsole(process: u32) -> i32;
    safe fn FreeConsole() -> i32;
}

pub(crate) fn attach_parent() -> bool {
    AttachConsole(ATTACH_PARENT_PROCESS) != 0
}

pub(crate) fn detach() {
    FreeConsole();
}

pub(crate) fn user_locale() -> String {
    fn iso(field: LocaleField) -> Option<String> {
        let mut bytes = [0; 16];
        let len = GetLocaleInfoA(LOCALE_USER_DEFAULT, field, &mut bytes, Length::Buffer);
        let text = bytes.get(..usize::try_from(len).ok()?.checked_sub(1)?)?;
        std::str::from_utf8(text).ok().map(str::to_owned)
    }
    iso(LocaleField::Language)
        .and_then(|language| Some((language, iso(LocaleField::Country)?)))
        .map_or_else(
            || "C".to_owned(),
            |(language, country)| format!("{language}_{country}.UTF-8"),
        )
}

pub(crate) fn roaming_folder() -> Result<Vec<u16>, &'static str> {
    #[repr(transparent)]
    struct Folder<'a>(CStrPtr<'a, u16>);

    // SAFETY: the shell allocates the terminated wide path with the COM
    // task allocator. Only this call can populate Folder. No borrowed
    // units leave the function and the allocation is freed even on error.
    #[allow(unsafe_code)]
    #[link(name = "shell32")]
    #[link(name = "ole32")]
    unsafe extern "system" {
        safe fn SHGetKnownFolderPath(
            id: &GUID,
            flags: u32,
            token: Option<std::ptr::NonNull<std::ffi::c_void>>,
            path: &mut Folder<'_>,
        ) -> i32;
        safe fn CoTaskMemFree(path: Folder<'_>);
    }

    struct Output<'a> {
        path: Folder<'a>,
    }
    impl Drop for Output<'_> {
        fn drop(&mut self) {
            CoTaskMemFree(std::mem::replace(&mut self.path, Folder(CStrPtr::NULL)));
        }
    }

    let mut folder = Output {
        path: Folder(CStrPtr::NULL),
    };
    let status = SHGetKnownFolderPath(
        &FOLDERID_RoamingAppData,
        KF_FLAG_CREATE as u32,
        None,
        &mut folder.path,
    );
    if status < 0 || folder.path.0.is_null() {
        return Err("Unable to determine where Application Data is stored");
    }
    Ok(folder.path.0.to_units().to_vec())
}

// The display drivers read these two exported 32-bit constants from
// the executable. graphics.def keeps them visible on MSVC and MinGW.
// SAFETY: this module provides the only definitions of both ABI names.
#[allow(unsafe_code)]
#[unsafe(export_name = "NvOptimusEnablement")]
pub static NVIDIA_HIGH_PERFORMANCE: u32 = 1;
#[allow(unsafe_code)]
#[unsafe(export_name = "AmdPowerXpressRequestHighPerformance")]
pub static AMD_HIGH_PERFORMANCE: i32 = 1;

pub(crate) fn initialize_crt() {
    // SAFETY: the desktop entry calls this before starting workers.
    // The CRT copies the two terminated strings. The previous locale
    // pointer is never used across a subsequent locale change.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn _putenv_s(key: CStrPtr<'_>, value: CStrPtr<'_>) -> i32;
        safe fn setlocale(category: i32, locale: CStrPtr<'_>) -> *const std::ffi::c_char;
    }
    setlocale(libc::LC_ALL, c".UTF8".into());

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = super::bundled_fontconfig_dir(&exe)
        && let Ok(path) = crate::assets::graphics_file(dir.as_os_str().as_encoded_bytes())
    {
        _putenv_s(c"FONTCONFIG_PATH".into(), path.as_c_str().into());
    }
}
