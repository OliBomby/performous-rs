//! Preserve equal-key order for the comparator-based libc++ sort used by
//! dance panels and artist lists. The indices are part of the output even
//! when the values of the keys are identical.

pub(super) fn sort<T: Copy>(values: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    if values.len() > 1 {
        divide(values, values.len().ilog2() * 2, None, less);
    }
}

// libc++ 15 and 16 use a different median and partition for vectors of
// indices. Both export rows and dance notes were sorted by index.
pub(super) fn legacy<T: Copy>(values: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    if values.len() > 1 {
        legacy_partition(values, 2 * values.len().ilog2(), less);
    }
}

fn legacy_partition<T: Copy>(v: &mut [T], depth: u32, less: &impl Fn(&T, &T) -> bool) {
    let n = v.len();
    if n <= 30 {
        insert(v, false, less);
        return;
    }
    if depth == 0 {
        heap(v, less);
        return;
    }
    let mut mid = n / 2;
    let small = [0, mid, n - 1];
    let large = [0, mid / 2, mid, mid + mid / 2, n - 1];
    let sample: &[usize] = if n < 1000 { &small } else { &large };
    let mut changed = false;
    for i in 1..sample.len() {
        for j in (1..=i).rev() {
            let (a, b) = (sample[j - 1], sample[j]);
            if !less(&v[b], &v[a]) {
                break;
            }
            v.swap(a, b);
            changed = true;
        }
    }

    let pivot = v[mid];
    let mut right = n - 1;
    if !less(&v[0], &pivot) {
        // Find a strict lower guard. If the pivot is already the
        // minimum, put all of its ties before the next partition.
        if let Some(index) = v[1..right].iter().rposition(|item| less(item, &pivot)) {
            right = index + 1;
            v.swap(0, right);
            changed = true;
        } else {
            let mut first = 1;
            while first < right {
                if !less(&pivot, &v[first]) {
                    first += 1;
                } else if less(&pivot, &v[right]) {
                    right -= 1;
                } else {
                    v.swap(first, right);
                    first += 1;
                    right -= 1;
                }
            }
            if first == right && !less(&pivot, &v[first]) {
                first += 1;
            }
            legacy_partition(&mut v[first..], depth - 1, less);
            return;
        }
    }

    let mut left = 1;
    while left < right {
        while left < right && less(&v[left], &pivot) {
            left += 1;
        }
        while left < right && !less(&v[right - 1], &pivot) {
            right -= 1;
        }
        if left == right {
            break;
        }
        right -= 1;
        v.swap(left, right);
        if left == mid {
            mid = right;
        }
        left += 1;
        changed = true;
    }
    if less(&pivot, &v[left]) {
        v.swap(mid, left);
        changed = true;
    }
    let (a, b) = v.split_at_mut(left);
    let b = &mut b[1..];
    if changed || !insert(a, true, less) {
        legacy_partition(a, depth - 1, less);
    }
    if changed || !insert(b, true, less) {
        legacy_partition(b, depth - 1, less);
    }
}

#[test]
fn legacy_sort_preserves_libcxx16_panel_ties() {
    let mut indices: Vec<_> = (0..31).collect();
    legacy(&mut indices, &|a, b| a % 3 < b % 3);
    assert_eq!(
        indices,
        [
            0, 30, 27, 3, 24, 21, 6, 18, 15, 9, 12, 10, 13, 16, 7, 19, 22, 4, 25, 28, 1, 11, 14, 8,
            17, 20, 5, 23, 26, 2, 29
        ]
    );
}

// Order a sample without exchanging equivalent values.
fn triple<T>(v: &mut [T], [a, b, c]: [usize; 3], less: &impl Fn(&T, &T) -> bool) {
    if less(&v[b], &v[a]) {
        v.swap(a, b);
    }
    if less(&v[c], &v[b]) {
        v.swap(b, c);
        if less(&v[b], &v[a]) {
            v.swap(a, b);
        }
    }
}

// A partition with no swaps gets a short insertion pass on each side.
// The first three entries do not count towards its eight relocations.
fn insert<T: Copy>(v: &mut [T], limited: bool, less: &impl Fn(&T, &T) -> bool) -> bool {
    let mut moved = 0;
    for i in 1..v.len() {
        let x = v[i];
        if !less(&x, &v[i - 1]) {
            continue;
        }
        let mut j = i;
        loop {
            v[j] = v[j - 1];
            j -= 1;
            if j == 0 || !less(&x, &v[j - 1]) {
                break;
            }
        }
        v[j] = x;
        if limited && i >= 3 {
            moved += 1;
            if moved == 8 {
                return i + 1 == v.len();
            }
        }
    }
    true
}

fn divide<T: Copy>(v: &mut [T], depth: u32, previous: Option<T>, less: &impl Fn(&T, &T) -> bool) {
    let n = v.len();
    if n < 24 {
        insert(v, false, less);
        return;
    }
    if depth == 0 {
        heap(v, less);
        return;
    }

    let mid = n / 2;
    if n <= 128 {
        triple(v, [mid, 0, n - 1], less);
    } else {
        for (i, center) in [mid, mid - 1, mid + 1].into_iter().enumerate() {
            triple(v, [i, center, n - 1 - i], less);
        }
        triple(v, [mid - 1, mid, mid + 1], less);
        v.swap(0, mid);
    }

    // When the preceding partition ends at this key, the left side
    // consists solely of duplicates and can be skipped entirely.
    let pivot = v[0];
    let repeated = previous.is_some_and(|p| !less(&p, &pivot));
    let belongs_left = |x: &T| {
        if repeated {
            !less(&pivot, x)
        } else {
            less(x, &pivot)
        }
    };
    let mut ordered = true;
    let (mut front, mut back) = (1, n);
    loop {
        while front < back && belongs_left(&v[front]) {
            front += 1;
        }
        while front < back && !belongs_left(&v[back - 1]) {
            back -= 1;
        }
        if front >= back {
            break;
        }
        back -= 1;
        v.swap(front, back);
        front += 1;
        ordered = false;
    }
    v.swap(0, front - 1);
    let (prefix, right) = v.split_at_mut(front);
    if repeated {
        divide(right, depth - 1, Some(pivot), less);
        return;
    }
    let left = &mut prefix[..front - 1];
    let done_left = ordered && insert(left, true, less);
    let done_right = ordered && insert(right, true, less);
    if !done_left {
        divide(left, depth - 1, previous, less);
    }
    if !done_right {
        let boundary = if done_left && previous.is_none() {
            None
        } else {
            Some(pivot)
        };
        divide(right, depth - 1, boundary, less);
    }
}

// On depth exhaustion the left child wins ties. During extraction
// the last element stays eligible until the hole reaches a leaf.
fn heap<T: Copy>(v: &mut [T], less: &impl Fn(&T, &T) -> bool) {
    let child = |v: &[T], parent| {
        let i: usize = 2 * parent + 1;
        if i >= v.len() {
            return None;
        }
        Some(if i + 1 < v.len() && less(&v[i], &v[i + 1]) {
            i + 1
        } else {
            i
        })
    };
    for root in (0..v.len() / 2).rev() {
        let mut i = root;
        while let Some(next) = child(v, i) {
            if less(&v[next], &v[i]) {
                break;
            }
            v.swap(i, next);
            i = next;
        }
    }
    for end in (1..v.len()).rev() {
        let top = v[0];
        let mut i = 0;
        while let Some(next) = child(&v[..=end], i) {
            v[i] = v[next];
            i = next;
        }
        if i < end {
            let last = v[end];
            while i > 0 && less(&v[(i - 1) / 2], &last) {
                v[i] = v[(i - 1) / 2];
                i = (i - 1) / 2;
            }
            v[i] = last;
        }
        v[end] = top;
    }
}

#[test]
fn equal_keys_keep_the_desktop_permutation_at_both_depth_limits() {
    // The positions distinguish ties in four interleaved panels.
    let less = |a: &usize, b: &usize| a % 4 < b % 4;
    let mut keys = (0..26).collect::<Vec<_>>();
    let mut fallback = keys.clone();
    sort(&mut keys, &less);
    divide(&mut fallback, 0, None, &less);
    assert_eq!(
        keys,
        [
            8, 24, 20, 16, 4, 0, 12, 13, 9, 5, 17, 21, 1, 25, 10, 6, 14, 18, 2, 22, 7, 11, 15, 3,
            19, 23
        ]
    );
    assert_eq!(
        fallback,
        [
            20, 4, 12, 8, 24, 16, 0, 13, 21, 25, 9, 17, 5, 1, 6, 14, 2, 10, 22, 18, 11, 23, 19, 3,
            7, 15
        ]
    );
}
