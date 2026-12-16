//! Comparisons and compatibility for older or unrecognized STLs.
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "platform")]
pub(crate) mod ffi {
    struct SortKey {
        bytes: Vec<u8>,
    }
    // SAFETY: reference algorithms sort indices and never retain the key slice.
    unsafe extern "C++" {
        include!("order.hh");
        fn native_order(keys: &[SortKey]) -> Result<Vec<usize>>;
        fn native_step_order(ends: &[f64]) -> Result<Vec<usize>>;
        fn native_shuffle(order: &mut [usize], seed: u32) -> Result<()>;
        fn native_choice(seed: u32, count: u64) -> u64;
    }
}
