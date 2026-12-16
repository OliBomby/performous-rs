//! Preserve the native audio summation and MIDI poll order. The platform
//! chooses both the initial number of buckets and how growth moves entries.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum Table {
    Gnu,
    Libcxx,
}

pub(crate) fn host() -> Table {
    if crate::platform::ffi::libcxx_order() {
        Table::Libcxx
    } else {
        Table::Gnu
    }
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

// Successive bucket counts at load factor one, through the largest
// addressable Vec<Vec<T>>. GNU uses its prime rehash policy and libc++
// rounds doubled capacity to the next prime.
impl Table {
    fn sizes(self) -> &'static [usize] {
        match self {
            Self::Gnu => &[
                13,
                29,
                59,
                127,
                257,
                541,
                1109,
                2357,
                5087,
                10273,
                20753,
                42043,
                85229,
                172933,
                351061,
                712697,
                1447153,
                2938679,
                5967347,
                12117689,
                24607243,
                49969847,
                101473717,
                206062531,
                418451333,
                849749479,
                1725587117,
                3504151727,
                8589934583,
                25769803693,
                68719476731,
                206158430123,
                412316860387,
                1099511627689,
                2199023255531,
                4398046511093,
                13194139533241,
                26388279066581,
                52776558133177,
                105553116266399,
                211106232532861,
                562949953421231,
                1125899906842597,
                4503599627370449,
                18014398509481951,
                36028797018963913,
                72057594037927931,
                288230376151711717,
                1152921504606846883,
            ],
            Self::Libcxx => &[
                2,
                5,
                11,
                23,
                47,
                97,
                197,
                397,
                797,
                1597,
                3203,
                6421,
                12853,
                25717,
                51437,
                102877,
                205759,
                411527,
                823117,
                1646237,
                3292489,
                6584983,
                13169977,
                26339969,
                52679969,
                105359939,
                210719881,
                421439783,
                842879579,
                1685759167,
                3371518343,
                6743036717,
                13486073473,
                26972146961,
                53944293929,
                107888587883,
                215777175787,
                431554351609,
                863108703229,
                1726217406467,
                3452434812973,
                6904869625999,
                13809739252051,
                27619478504183,
                55238957008387,
                110477914016779,
                220955828033581,
                441911656067171,
                883823312134381,
                1767646624268779,
                3535293248537579,
                7070586497075177,
                14141172994150357,
                28282345988300791,
                56564691976601587,
                113129383953203213,
                226258767906406483,
                452517535812813007,
                905035071625626043,
            ],
        }
    }

    pub(crate) fn initial(self) -> usize {
        self.sizes()[0]
    }

    pub(crate) fn next(self, size: usize) -> Option<usize> {
        self.sizes().iter().copied().find(|&n| n > size)
    }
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

    fn regroup(
        table: Table,
        items: impl Iterator<Item = T>,
        size: usize,
        hash: impl Fn(&T) -> u64,
    ) -> Self {
        let mut larger = Self::new(size);
        let mut first_run: Option<usize> = None;
        for item in items {
            let h = hash(&item);
            if table == Table::Libcxx {
                // libc++ appends to the last new bucket. A collision
                // with an earlier one moves to its front without changing
                // which bucket is last. Reverse each initial run once to
                // counter the reverse iteration in entries().
                let slot = larger.index(h);
                if larger.slots[slot].is_empty()
                    && let Some(previous) = first_run.replace(slot)
                {
                    larger.slots[previous].reverse();
                }
            }
            larger.push(h, item);
        }
        if let Some(first) = first_run {
            larger.slots[first].reverse();
        }
        if table == Table::Libcxx {
            larger.used.reverse();
        }
        larger
    }
}

impl Table {
    pub(crate) fn rehash<T>(self, items: &mut Vec<T>, size: usize, hash: impl Fn(&T) -> u64) {
        let groups = Groups::regroup(self, items.drain(..), size, hash);
        items.extend(groups.entries());
    }

    pub(crate) fn arrange<T>(
        self,
        items: impl Iterator<Item = T>,
        hash: impl Fn(&T) -> u64,
        same: impl Fn(&T, &T) -> bool,
    ) -> Vec<T> {
        let initial = self.initial();
        // The usual case only needs the result allocation.
        if let Some(size) = items.size_hint().1
            && size <= initial
        {
            let mut order = Vec::with_capacity(size);
            for item in items {
                if let Some(at) = position(order.iter(), &item, |v| hash(v) % initial as u64, &same)
                {
                    order.insert(at, item);
                }
            }
            return order;
        }
        let mut groups = Groups::new(initial);
        for item in items {
            let h = hash(&item);
            if groups.slots[groups.index(h)]
                .iter()
                .any(|old| same(old, &item))
            {
                continue;
            }
            if groups.len == groups.slots.len() {
                let size = self.next(groups.len).expect("bounded table size");
                groups = Groups::regroup(self, groups.entries(), size, &hash);
            }
            groups.push(h, item);
        }
        groups.entries().collect()
    }
}

#[test]
fn desktop_tables_grow_past_the_previous_fallback() {
    assert_eq!(Table::Gnu.next(10273), Some(20753));
    assert_eq!(Table::Libcxx.next(12853), Some(25717));
}

#[test]
fn libcxx_port_collisions_keep_the_first_run_during_growth() {
    // 19 and 8 stay in order across an intervening collision.
    let keys = [15u64, 8, 19, 13, 2, 4, 15, 2, 18, 7];
    assert_eq!(
        Table::Libcxx.arrange(keys.into_iter(), |&key| key, u64::eq),
        [7, 18, 13, 2, 19, 8, 4, 15]
    );

    // Includes nonadjacent collisions, contiguous runs and a duplicate.
    let keys = [
        10u64, 12, 16, 6, 9, 2, 11, 7, 3, 33, 1, 44, 13, 22, 18, 17, 5, 4, 0, 9, 19, 21, 23, 55, 49,
    ];
    assert_eq!(
        Table::Libcxx.arrange(keys.into_iter(), |&key| key, u64::eq),
        [
            19, 23, 0, 4, 5, 17, 18, 22, 13, 21, 44, 3, 7, 10, 33, 11, 49, 2, 55, 9, 6, 16, 1, 12
        ]
    );
}
