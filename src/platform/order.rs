//! Preserve the desktop standard library ordering of equivalent keys. In a dance chord this
//! decides which panel is visited first, even when every end time is equal.
//! A stable sort and Rust's unstable sort both give different permutations.

/// Move owned values into the requested order without allocating a second
/// set of handles. Each index must occur exactly once.
pub(crate) fn apply<T>(values: &mut [T], mut order: Vec<usize>) {
    assert_eq!(values.len(), order.len());
    // order[destination] gives its source. Follow each cycle while
    // marking its completed destinations, without cloning entries.
    for start in 0..values.len() {
        let mut slot = start;
        while order[slot] != start {
            let from = std::mem::replace(&mut order[slot], slot);
            assert_ne!(from, slot, "duplicate source in permutation");
            values.swap(slot, from);
            slot = from;
        }
        order[slot] = slot;
    }
}

pub(crate) enum Sort {
    Gnu,
    Libcxx,
}

pub(crate) fn host() -> Option<Sort> {
    if super::ffi::gnu_order() {
        Some(Sort::Gnu)
    } else if super::ffi::libcxx_introsort() {
        Some(Sort::Libcxx)
    } else {
        None
    }
}

impl Sort {
    pub(crate) fn sort<T: Copy>(&self, values: &mut [T], less: impl Fn(&T, &T) -> bool) {
        if values.len() < 2 {
            return;
        }
        match self {
            Self::Gnu => partition(values, values.len().ilog2() * 2, &less),
            Self::Libcxx => super::libcxx_sort::sort(values, &less),
        }
    }
}

fn partition<T: Copy>(values: &mut [T], depth: u32, less: &impl Fn(&T, &T) -> bool) {
    if values.len() <= 16 {
        // The partitions are already ordered relative to one another.
        // Inserting within each of them gives the same stable finish.
        for i in 1..values.len() {
            let item = values[i];
            let mut j = i;
            while j > 0 && less(&item, &values[j - 1]) {
                values[j] = values[j - 1];
                j -= 1;
            }
            values[j] = item;
        }
        return;
    }
    if depth == 0 {
        heap_sort(values, less);
        return;
    }

    // The sample excludes the first slot. Retain the middle element when
    // all three compare equal, and put the displaced first element there.
    let a = 1;
    let b = values.len() / 2;
    let c = values.len() - 1;
    let before = |x: usize, y: usize| less(&values[x], &values[y]);
    let median = if before(a, b) {
        if before(b, c) {
            b
        } else if before(a, c) {
            c
        } else {
            a
        }
    } else if before(a, c) {
        a
    } else if before(b, c) {
        c
    } else {
        b
    };
    values.swap(0, median);
    let pivot = values[0];
    let (mut left, mut right) = (1, values.len() - 1);
    loop {
        while less(&values[left], &pivot) {
            left += 1;
        }
        while less(&pivot, &values[right]) {
            right -= 1;
        }
        if left >= right {
            break;
        }
        values.swap(left, right);
        left += 1;
        right -= 1;
    }
    let (low, high) = values.split_at_mut(left);
    partition(high, depth - 1, less);
    partition(low, depth - 1, less);
}

// A bad run of pivots falls back to a max heap. Promote the right child
// on ties, then insert the saved item on the way back up.
fn heap_sort<T: Copy>(values: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    let repair = |heap: &mut [T], start: usize| {
        let saved = heap[start];
        let mut hole = start;
        while hole < heap.len() / 2 {
            let left = hole * 2 + 1;
            let right = left + 1;
            let child = if right < heap.len() && !less(&heap[right], &heap[left]) {
                right
            } else {
                left
            };
            heap[hole] = heap[child];
            hole = child;
        }
        while hole > start {
            let parent = (hole - 1) / 2;
            if !less(&heap[parent], &saved) {
                break;
            }
            heap[hole] = heap[parent];
            hole = parent;
        }
        heap[hole] = saved;
    };
    for start in (0..values.len() / 2).rev() {
        repair(values, start);
    }
    for end in (1..values.len()).rev() {
        values.swap(0, end);
        repair(&mut values[..end], 0);
    }
}
