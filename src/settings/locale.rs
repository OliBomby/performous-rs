//! Only ICU locale setup and scripted device lists require the host.
//! Live settings, menu entries and the saved document remain Rust values.
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "settings")]
pub(super) mod ffi {
    // SAFETY: Test labels copy translations without retaining the key.
    // The device catalog outlives the labels that expose it.
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    unsafe extern "C++" {
        type Labels;
        #[cfg(any(feature = "webserver", feature = "desktop-sdl"))]
        #[namespace = ""]
        #[cxx_name = "configLabels"]
        fn config_labels() -> Result<&'static Labels>;
        #[cfg(feature = "native-tests")]
        fn scripted_labels(self: &Labels) -> bool;
        #[cfg(feature = "native-tests")]
        #[cxx_name = "translate"]
        fn scripted_translation(self: &Labels, key: &[u8]) -> Result<Vec<u8>>;
        fn audio_apis(self: &Labels) -> Result<&Discovery>;
    }
    // SAFETY: The PortAudio catalog is a stateless process static.
    #[cfg(all(
        feature = "desktop-sdl",
        not(feature = "native-tests"),
        not(feature = "portaudio")
    ))]
    unsafe extern "C++" {
        #[namespace = "portaudio"]
        #[cxx_name = "apis"]
        fn desktop_apis() -> Result<&'static Discovery>;
    }

    // SAFETY: the desktop owns the ICU handles.
    // These calls copy strings and never keep references to settings.
    unsafe extern "C++" {
        include!("settingshost.hh");
        type LocaleHost;
        #[namespace = "i18n"]
        fn catalog() -> Result<UniquePtr<LocaleHost>>;
        #[cfg(feature = "native-tests")]
        fn add_path(self: Pin<&mut LocaleHost>, path: &[u8]) -> Result<()>;
        #[cfg(feature = "native-tests")]
        fn start_catalog(self: Pin<&mut LocaleHost>) -> Result<()>;
        #[cfg(feature = "native-tests")]
        fn preload(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        #[cfg(feature = "native-tests")]
        fn system_locale(self: &LocaleHost) -> Result<String>;
        #[cfg(feature = "native-tests")]
        fn scripted_locale(self: &LocaleHost) -> bool;
        #[cfg(feature = "native-tests")]
        #[cxx_name = "select_locale"]
        fn scripted_select(self: Pin<&mut LocaleHost>, key: &str) -> Result<String>;
        #[cfg(feature = "native-tests")]
        #[cxx_name = "order"]
        fn scripted_order(
            self: Pin<&mut LocaleHost>,
            locale: &str,
            keyword: &str,
        ) -> Result<String>;
        #[cfg(feature = "native-tests")]
        fn install_messages(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn publish_collators(self: Pin<&mut LocaleHost>, search: &str, sort: &str) -> Result<()>;
    }

    impl UniquePtr<LocaleHost> {}

    #[cfg(any(not(feature = "portaudio"), feature = "native-tests"))]
    extern "C++" {
        include!("streamhost.hh");
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
    }
}
