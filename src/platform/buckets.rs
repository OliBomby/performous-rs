//! Preserve iteration order in small native tables. The GNU builds
//! start with 13 buckets and grow when the next insertion exceeds it.
pub(crate) const BUCKETS: usize = 13;

pub(crate) fn gnu() -> bool {
    cfg!(all(target_endian = "little", target_pointer_width = "64"))
        && crate::platform::ffi::gnu_order()
}

// A new bucket goes to the front of the list. A collision goes to the
// front of that bucket's contiguous group. The first duplicate wins.
pub(crate) fn position<K: Copy + Eq>(
    keys: impl Iterator<Item = K>,
    name: K,
    bucket: impl Fn(K) -> u64,
) -> Option<usize> {
    let wanted = bucket(name);
    let mut head = None;
    for (i, key) in keys.enumerate() {
        if key == name {
            return None;
        }
        if head.is_none() && bucket(key) == wanted {
            head = Some(i);
        }
    }
    Some(head.unwrap_or(0))
}
