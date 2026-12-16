//! Only translation, ICU locale setup and device discovery require the host.
//! Live settings, menu entries and the saved document remain Rust values.
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "settings")]
pub(super) mod ffi {
    // SAFETY: The adapter copies translations without retaining the key.
    // The device catalog outlives the labels that expose it.
    unsafe extern "C++" {
        include!("settingshost.hh");
        type Labels;
        #[cfg(any(feature = "webserver", feature = "desktop-sdl"))]
        #[namespace = ""]
        #[cxx_name = "configLabels"]
        fn config_labels() -> Result<&'static Labels>;
        fn translate(self: &Labels, key: &[u8]) -> Result<Vec<u8>>;
        fn extended_count(self: &Labels, pattern: &str, count: usize) -> Result<String>;
        fn audio_apis(self: &Labels) -> Result<&Discovery>;
    }
    // SAFETY: the desktop owns the locale generator and ICU handles.
    // These calls copy strings and never keep references to settings.
    unsafe extern "C++" {
        type LocaleHost;
        #[namespace = "i18n"]
        fn catalog() -> Result<UniquePtr<LocaleHost>>;
        #[cfg(windows)]
        #[namespace = "i18n"]
        fn catalog_root() -> Result<UniquePtr<CxxString>>;
        fn add_path(self: Pin<&mut LocaleHost>, path: &[u8]) -> Result<()>;
        fn start_catalog(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn preload(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn system_locale(self: &LocaleHost) -> Result<String>;
        fn select_locale(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn standard_order(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn search_order(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn install_messages(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn publish_collators(self: Pin<&mut LocaleHost>) -> Result<()>;
    }

    impl UniquePtr<LocaleHost> {}

    extern "C++" {
        include!("streamhost.hh");
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
    }
}
