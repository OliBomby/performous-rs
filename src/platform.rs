//! Host defaults and platform services.
#[cfg(not(performous_native_tables))]
pub(crate) mod buckets;
mod libcxx_sort;
pub(crate) mod order;
pub(crate) mod paths;
pub(crate) mod random;
mod shuffle;
#[cfg(any(test, performous_native_tables))]
pub(crate) mod tables;
pub(crate) use shuffle::shuffle;
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "platform")]
mod native {
    struct SortKey {
        bytes: Vec<u8>,
    }
    // SAFETY: primitive results are copied. The native fallback sorts
    // indices only, without modifying or retaining the key slice.
    unsafe extern "C++" {
        include!("order.hh");
        fn gnu_order() -> bool;
        fn libcxx_order() -> bool;
        fn libcxx_wide_hash() -> bool;
        fn libcxx_introsort() -> bool;
        fn native_order(keys: &[SortKey]) -> Result<Vec<usize>>;
        fn native_step_order(ends: &[f64]) -> Result<Vec<usize>>;
        include!("random.hh");
        fn shuffle_seed() -> Result<u32>;
        fn paired_shuffle() -> bool;
        fn native_shuffle(order: &mut [usize], seed: u32) -> Result<()>;
        fn random_sample() -> [i32; 2];
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Defaults {
        macos: bool,
        modifier: u16,
        backend: i32,
    }

    extern "Rust" {
        fn defaults() -> Defaults;
    }
}

pub mod ffi {
    pub use super::{Bundle, native::*};
}

use ffi::Defaults;

pub struct Bundle {
    pub language: String,
    pub fonts: String,
    pub library: String,
    pub config: String,
}

#[cfg(any(test, all(feature = "desktop-sdl", target_os = "macos")))]
impl Bundle {
    pub(crate) fn apply(self, mut set: impl FnMut(&'static std::ffi::CStr, String)) {
        set(c"LANG", self.language);
        set(c"FONTCONFIG_PATH", self.fonts);
        set(c"PANGO_LIBDIR", self.library);
        set(c"PANGO_SYSCONFDIR", self.config);
        set(c"GDK_PIXBUF_MODULE_FILE", String::new());
    }
}

pub fn defaults() -> Defaults {
    for_system(std::env::consts::OS)
}

fn for_system(system: &str) -> Defaults {
    let macos = system == "macos";
    Defaults {
        macos,
        modifier: if macos { 0xc00 } else { 0xc0 },
        backend: match system {
            "windows" => 13, // WASAPI
            "macos" => 5,    // Core Audio
            "solaris" | "illumos" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" => 7, // OSS
            _ => 8,          // ALSA
        },
    }
}

#[cfg(any(test, all(feature = "desktop-sdl", target_os = "macos")))]
pub(crate) fn desktop_bundle(
    resources: &str,
    preferred: impl FnOnce() -> String,
) -> Result<Bundle, &'static str> {
    if resources.is_empty() {
        return Err("Failed to get a path for the app bundle.");
    }
    Ok(bundle(resources, &preferred()))
}

pub fn bundle(resources: &str, preferred: &str) -> Bundle {
    let root = resources.trim_end_matches('/');
    let language = if preferred.is_empty() {
        "en_US.UTF-8".into()
    } else if let Some((language, region)) = preferred.split_once('-') {
        format!("{language}_{region}.UTF-8")
    } else {
        preferred.into()
    };
    Bundle {
        language,
        fonts: format!("{root}/etc/fonts"),
        library: format!("{root}/lib"),
        config: format!("{root}/etc"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_selects_both_sides_of_command_or_control_and_the_native_audio_api() {
        for (os, backend) in [
            ("linux", 8),
            ("windows", 13),
            ("macos", 5),
            ("freebsd", 7),
            ("solaris", 7),
        ] {
            let options = for_system(os);
            assert_eq!(options.backend, backend);
            assert_eq!(options.macos, os == "macos");
            assert_eq!(
                options.modifier,
                if options.macos {
                    0x400 | 0x800
                } else {
                    0x40 | 0x80
                }
            );
        }
        assert_eq!(defaults(), for_system(std::env::consts::OS));
    }

    #[test]
    fn missing_bundle_fails_before_reading_preferences() {
        let result = desktop_bundle("", || panic!("unexpected preference lookup"));
        assert_eq!(
            result.err(),
            Some("Failed to get a path for the app bundle.")
        );
    }

    #[test]
    fn bundle_installs_all_desktop_paths_in_order_and_resets_the_pixbuf_override() {
        let env = desktop_bundle("/Applications/歌/Resources/", || "nl-NL".into()).unwrap();
        let mut calls = Vec::new();
        env.apply(|name, value| calls.push((name, value)));
        assert_eq!(
            calls,
            [
                (c"LANG", "nl_NL.UTF-8".into()),
                (
                    c"FONTCONFIG_PATH",
                    "/Applications/歌/Resources/etc/fonts".into()
                ),
                (c"PANGO_LIBDIR", "/Applications/歌/Resources/lib".into()),
                (c"PANGO_SYSCONFDIR", "/Applications/歌/Resources/etc".into()),
                (c"GDK_PIXBUF_MODULE_FILE", String::new()),
            ]
        );
    }

    #[test]
    fn bundle_preserves_regionless_preferences_and_only_changes_the_first_separator() {
        assert_eq!(bundle("/", "").language, "en_US.UTF-8");
        assert_eq!(bundle("/", "fr").language, "fr");
        assert_eq!(bundle("/", "zh-Hant-TW").language, "zh_Hant-TW.UTF-8");
        let paths = bundle("/Applications/歌/Resources/", "nl-NL");
        assert_eq!(paths.language, "nl_NL.UTF-8");
        assert_eq!(paths.fonts, "/Applications/歌/Resources/etc/fonts");
        assert_eq!(paths.config, "/Applications/歌/Resources/etc");
        assert_eq!(paths.library, "/Applications/歌/Resources/lib");
    }
}
