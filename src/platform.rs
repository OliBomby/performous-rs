//! Host defaults and platform services.
#[cfg(target_os = "macos")]
pub(crate) mod apple;

#[cfg(all(windows, not(target_env = "gnu")))]
pub(crate) mod msvc;
pub(crate) mod paths;

#[cfg(windows)]
pub(crate) mod windows;

// Launchers choose the working directory. Leave the host's font configuration
// alone for developer builds that have no config next to the executable.
#[cfg(any(windows, test))]
fn bundled_fontconfig_dir(exe: &std::path::Path) -> Option<&std::path::Path> {
    let dir = dunce::simplified(exe).parent()?;
    dir.join("fonts.conf").is_file().then_some(dir)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Defaults {
    pub macos: bool,
    pub modifier: u16,
    pub backend: i32,
}

#[cfg(any(test, target_os = "macos"))]
pub struct Bundle {
    pub language: String,
    pub fonts: String,
    pub library: String,
    pub config: String,
}

#[cfg(any(test, target_os = "macos"))]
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

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn desktop_bundle(
    resources: &str,
    preferred: impl FnOnce() -> String,
) -> Result<Bundle, &'static str> {
    if resources.is_empty() {
        return Err("Failed to get a path for the app bundle.");
    }
    Ok(bundle(resources, &preferred()))
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn bundle(resources: &str, preferred: &str) -> Bundle {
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
    fn windows_fontconfig_uses_the_package_directory_only_when_staged() {
        let package = tempfile::tempdir().unwrap();
        let exe = package.path().join("Performous.exe");
        assert_eq!(bundled_fontconfig_dir(&exe), None);
        std::fs::write(package.path().join("fonts.conf"), "").unwrap();
        assert_eq!(
            bundled_fontconfig_dir(&exe),
            Some(dunce::simplified(package.path()))
        );
    }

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
