//! Preserve iteration order in the native audio and MIDI tables. The GNU builds
//! start with 13 buckets and grow when the next insertion exceeds it.
pub(crate) const BUCKETS: usize = 13;

pub(crate) fn gnu() -> bool {
    cfg!(all(target_endian = "little", target_pointer_width = "64"))
        && crate::platform::ffi::gnu_order()
}

// A new bucket goes to the front of the list. A collision goes to the
// front of that bucket's contiguous group. The first duplicate wins.
pub(crate) fn position<K: Copy>(
    keys: impl Iterator<Item = K>,
    name: K,
    bucket: impl Fn(K) -> u64,
    same: impl Fn(K, K) -> bool,
) -> Option<usize> {
    let wanted = bucket(name);
    let mut head = None;
    for (i, key) in keys.enumerate() {
        if same(key, name) {
            return None;
        }
        if head.is_none() && bucket(key) == wanted {
            head = Some(i);
        }
    }
    Some(head.unwrap_or(0))
}

// Successive bucket counts in the desktop GNU STL at load factor one.
// Keep using the platform implementation for tables beyond this range.
const GROWTH: &[usize] = &[BUCKETS, 29, 59, 127, 257, 541, 1109, 2357, 5087, 10273];
pub(crate) const LIMIT: usize = GROWTH[GROWTH.len() - 1];

pub(crate) fn next(size: usize) -> Option<usize> {
    GROWTH.iter().copied().find(|&n| n > size)
}

// Append to the ends of the groups and reverse both levels on traversal.
// A rehash visits the old list from its head, not in insertion order.
struct Groups<T> {
    slots: Vec<Vec<T>>,
    used: Vec<usize>,
    len: usize,
}

impl<T> Groups<T> {
    fn new(size: usize) -> Self {
        Self {
            slots: (0..size).map(|_| Vec::new()).collect(),
            used: Vec::new(),
            len: 0,
        }
    }

    fn index(&self, hash: u64) -> usize {
        (hash % self.slots.len() as u64) as usize
    }

    fn push(&mut self, hash: u64, item: T) {
        let index = self.index(hash);
        if self.slots[index].is_empty() {
            self.used.push(index);
        }
        self.slots[index].push(item);
        self.len += 1;
    }

    fn entries(mut self) -> impl Iterator<Item = T> {
        self.used
            .into_iter()
            .rev()
            .flat_map(move |i| std::mem::take(&mut self.slots[i]).into_iter().rev())
    }

    fn regroup(items: impl Iterator<Item = T>, size: usize, hash: impl Fn(&T) -> u64) -> Self {
        let mut larger = Self::new(size);
        for item in items {
            larger.push(hash(&item), item);
        }
        larger
    }
}

pub(crate) fn rehash<T>(items: &mut Vec<T>, size: usize, hash: impl Fn(&T) -> u64) {
    let groups = Groups::regroup(items.drain(..), size, hash);
    items.extend(groups.entries());
}

pub(crate) fn arrange<T>(
    items: impl Iterator<Item = T>,
    hash: impl Fn(&T) -> u64,
    same: impl Fn(&T, &T) -> bool,
) -> Vec<T> {
    // The usual case only needs the result allocation.
    if let Some(size) = items.size_hint().1
        && size <= BUCKETS
    {
        let mut order = Vec::with_capacity(size);
        for item in items {
            if let Some(at) = position(order.iter(), &item, |v| hash(v) % BUCKETS as u64, &same) {
                order.insert(at, item);
            }
        }
        return order;
    }
    let mut groups = Groups::new(BUCKETS);
    for item in items {
        let h = hash(&item);
        if groups.slots[groups.index(h)]
            .iter()
            .any(|old| same(old, &item))
        {
            continue;
        }
        if groups.len == groups.slots.len() {
            let size = next(groups.len).expect("bounded table size");
            groups = Groups::regroup(groups.entries(), size, &hash);
        }
        groups.push(h, item);
    }
    groups.entries().collect()
}
