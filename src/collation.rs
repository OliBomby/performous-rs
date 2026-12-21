//! A language switch publishes both orders together. Only locale IDs and
//! strength cross threads. Each query or export owns its ICU state.
#[cfg(performous_desktop)]
mod driver;
#[cfg(all(feature = "native-tests", performous_desktop))]
pub(crate) use driver::ArtistCollator;
#[cfg(performous_desktop)]
pub(crate) use driver::{Search, copy_collator, publish, set_strength};

// Cargo's standalone harness does not link the desktop ICU libraries.
#[cfg(not(performous_desktop))]
mod standalone {
    pub(crate) struct ArtistCollator;
    pub(crate) fn copy_collator() -> Result<ArtistCollator, String> {
        Err("Missing ICU collator".into())
    }
    impl ArtistCollator {
        pub(crate) fn artist_key(&self, _: &[u16], _: &mut [u8]) -> Result<i32, String> {
            Err("Missing ICU collator".into())
        }
    }
    pub(crate) fn publish(_: &str, _: &str) -> Result<(), String> {
        Err("Opening a locale catalog requires the desktop build".into())
    }
    pub(crate) fn set_strength(_: bool) {}
    pub(crate) struct Search;
    impl Search {
        pub(crate) fn new(_: Vec<u16>) -> Result<Self, String> {
            Err("Missing ICU collator".into())
        }
        pub(crate) fn matches(&mut self, _: Vec<u16>) -> Result<bool, String> {
            Ok(false)
        }
    }
}
#[cfg(not(performous_desktop))]
pub(crate) use standalone::*;
