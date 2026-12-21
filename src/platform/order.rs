//! Preserve the desktop standard library ordering of equivalent keys. In a dance chord this
//! decides which panel is visited first, even when every end time is equal.
//! A stable sort and Rust's unstable sort both give different permutations.

/// Move owned values into the requested order without allocating a second
/// set of handles. Each index must occur exactly once.
#[cfg(any(
    test,
    performous_portmidi,
    performous_native_sort,
    performous_native_shuffle
))]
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
    LibcxxLegacy,
    Msvc,
}

#[cfg(not(performous_native_sort))]
pub(crate) fn host() -> Sort {
    if cfg!(performous_msvc) {
        Sort::Msvc
    } else if cfg!(performous_libcxx_legacy) {
        Sort::LibcxxLegacy
    } else if cfg!(performous_libcxx) {
        Sort::Libcxx
    } else {
        Sort::Gnu
    }
}

impl Sort {
    pub(crate) fn sort<T: Copy>(&self, values: &mut [T], less: impl Fn(&T, &T) -> bool) {
        if values.len() < 2 {
            return;
        }
        match self {
            Self::Msvc => msvc_sort(values, values.len(), &less),
            Self::Gnu => partition(values, values.len().ilog2() * 2, &less),
            Self::LibcxxLegacy => super::libcxx_sort::legacy(values, &less),
            Self::Libcxx => super::libcxx_sort::sort(values, &less),
        }
    }
}

fn insertion_sort<T: Copy>(values: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    for i in 1..values.len() {
        let item = values[i];
        let mut j = i;
        while j > 0 && less(&item, &values[j - 1]) {
            values[j] = values[j - 1];
            j -= 1;
        }
        values[j] = item;
    }
}

// MSVC collects ties in the middle. Preserve the sample swaps too, since
// each equal key can refer to a different dance panel or song.
fn msvc_sort<T: Copy>(items: &mut [T], budget: usize, less: &impl Fn(&T, &T) -> bool) {
    let len = items.len();
    if len <= 32 {
        return insertion_sort(items, less);
    }
    if budget == 0 {
        return heap_sort(items, less);
    }

    let mid = len / 2;
    let last = len - 1;
    let mut sample = |a: usize, b: usize, c: usize| {
        if less(&items[b], &items[a]) {
            items.swap(a, b);
        }
        if less(&items[c], &items[b]) {
            items.swap(b, c);
            if less(&items[b], &items[a]) {
                items.swap(a, b);
            }
        }
    };
    if len <= 41 {
        sample(0, mid, last);
    } else {
        let step = len / 8;
        sample(0, step, 2 * step);
        sample(mid - step, mid, mid + step);
        sample(last - 2 * step, last - step, last);
        sample(step, mid, last - step);
    }

    // Scan outwards. The middle range holds ties and the two regions
    // between it and the cursors are already on the correct side.
    let pivot = items[mid];
    let (mut begin, mut end) = (mid, mid + 1);
    let (mut left, mut right) = (begin, end);
    loop {
        while right < len && !less(&items[right], &pivot) {
            if !less(&pivot, &items[right]) {
                items.swap(right, end);
                end += 1;
            }
            right += 1;
        }
        while left > 0 && !less(&pivot, &items[left - 1]) {
            if !less(&items[left - 1], &pivot) {
                begin -= 1;
                items.swap(left - 1, begin);
            }
            left -= 1;
        }
        match (left == 0, right == len) {
            (true, true) => break,
            (false, false) => {
                left -= 1;
                items.swap(left, right);
                right += 1;
            }
            // One cursor is exhausted. Shift the tie range by one to
            // make room for the item found on the other side.
            (true, false) => {
                if end < right {
                    items.swap(begin, end);
                }
                items.swap(begin, right);
                begin += 1;
                end += 1;
                right += 1;
            }
            (false, true) => {
                begin -= 1;
                end -= 1;
                left -= 1;
                items.swap(left, begin);
                items.swap(begin, end);
            }
        }
    }

    let next = budget / 2 + budget / 4;
    msvc_sort(&mut items[..begin], next, less);
    msvc_sort(&mut items[end..], next, less);
}

#[test]
fn msvc_keeps_the_native_panel_order_when_chords_span_a_partition() {
    let mut panels: Vec<_> = (0..33).collect();
    Sort::Msvc.sort(&mut panels, |&a, &b| a % 3 < b % 3);
    assert_eq!(
        panels,
        [
            0, 21, 30, 3, 12, 27, 6, 15, 24, 9, 18, 1, 4, 7, 10, 13, 16, 19, 22, 25, 28, 31, 14,
            23, 8, 17, 26, 5, 20, 29, 2, 11, 32
        ]
    );
}

fn partition<T: Copy>(values: &mut [T], depth: u32, less: &impl Fn(&T, &T) -> bool) {
    if values.len() <= 16 {
        // The partitions are already ordered relative to one another.
        // Inserting within each of them gives the same stable finish.
        insertion_sort(values, less);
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
