//! STL order reference for Cargo comparisons and hosts without a Rust ABI match.
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "playback")]
pub(crate) mod ffi {
    struct MixKey<'a> {
        name: &'a str,
        index: usize,
    }
    // SAFETY: The native containers copy keys on insertion, return owned
    // order vectors, and never retain a reference to the song or a decoder.
    unsafe extern "C++" {
        include!("mixorder.hh");
        fn midi_order(ports: &[u32]) -> Result<Vec<usize>>;
        type SampleOrder;
        fn name_hash(name: &str) -> u64;
        #[Self = "SampleOrder"]
        fn columns(keys: &[String]) -> Result<Vec<String>>;
        fn native_order(keys: &[MixKey<'_>]) -> Result<Vec<usize>>;
        fn sample_order() -> Result<UniquePtr<SampleOrder>>;
        fn insert(self: Pin<&mut SampleOrder>, name: &str) -> Result<Vec<String>>;
        fn erase(self: Pin<&mut SampleOrder>, name: &str) -> Result<()>;
    }
}

use crate::library::ffi::Music as Files;
// Only the platform container order is native on unsupported hosts.
// Never pass filenames or chart storage to the ordering adapter.
pub(crate) fn stems(files: &Files) -> Result<Vec<usize>, crate::HostError> {
    let keys: Vec<_> = files
        .stems
        .iter()
        .enumerate()
        .filter(|(_, stem)| !stem.file.is_empty())
        .map(|(index, stem)| ffi::MixKey {
            name: &stem.name,
            index,
        })
        .collect();
    ffi::native_order(&keys)
}

#[cfg(performous_native_tables)]
pub(crate) fn microphone_columns(keys: Vec<String>) -> Result<Vec<String>, crate::HostError> {
    ffi::SampleOrder::columns(&keys)
}

#[cfg(performous_native_tables)]
pub(crate) struct Effects(cxx::UniquePtr<ffi::SampleOrder>);

#[cfg(performous_native_tables)]
impl Default for Effects {
    fn default() -> Self {
        Self(cxx::UniquePtr::null())
    }
}

#[cfg(performous_native_tables)]
impl Effects {
    pub(crate) fn insert(
        &mut self,
        name: &str,
    ) -> Result<std::borrow::Cow<'_, [String]>, crate::HostError> {
        if self.0.is_null() {
            self.0 = ffi::sample_order()?;
        }
        self.0.pin_mut().insert(name).map(std::borrow::Cow::Owned)
    }

    pub(crate) fn erase(&mut self, name: &str) -> Result<(), crate::HostError> {
        if let Some(native) = self.0.as_mut() {
            native.erase(name)?;
        }
        Ok(())
    }
}
