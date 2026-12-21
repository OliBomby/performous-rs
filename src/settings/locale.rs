//! Device lists and scripted language changes for embedded hosts.
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "settings")]
pub(super) mod ffi {
    // SAFETY: Test labels copy translations without retaining the key.
    // The device catalog outlives the labels that expose it.
    unsafe extern "C++" {
        type Labels;
        #[cfg(any(feature = "webserver", feature = "desktop-sdl"))]
        #[namespace = ""]
        #[cxx_name = "configLabels"]
        fn config_labels() -> Result<&'static Labels>;
        fn scripted_labels(self: &Labels) -> bool;
        #[cxx_name = "translate"]
        fn scripted_translation(self: &Labels, key: &[u8]) -> Result<Vec<u8>>;
        fn audio_apis(self: &Labels) -> Result<&Discovery>;
    }

    // SAFETY: scripted hosts copy strings and retain no setting references.
    unsafe extern "C++" {
        include!("settingshost.hh");
        type LocaleHost;
        fn add_path(self: Pin<&mut LocaleHost>, path: &[u8]) -> Result<()>;
        fn start_catalog(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn preload(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn system_locale(self: &LocaleHost) -> Result<String>;
        fn scripted_locale(self: &LocaleHost) -> bool;
        #[cxx_name = "select_locale"]
        fn scripted_select(self: Pin<&mut LocaleHost>, key: &str) -> Result<String>;
        #[cxx_name = "order"]
        fn scripted_order(
            self: Pin<&mut LocaleHost>,
            locale: &str,
            keyword: &str,
        ) -> Result<String>;
        fn install_messages(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn publish_collators(self: Pin<&mut LocaleHost>, search: &str, sort: &str) -> Result<()>;
    }

    impl UniquePtr<LocaleHost> {}

    extern "C++" {
        include!("streamhost.hh");
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
    }
}
