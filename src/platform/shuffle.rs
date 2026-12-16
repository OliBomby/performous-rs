//! Playlist and artwork shuffles each use a fresh MT19937 seed. They
//! never advance the CRT sequence used by instruments and the audio clock.
use super::ffi;

#[derive(Copy, Clone, Debug)]
enum Scheme {
    Gnu,
    Libcxx,
    Native,
}

fn host() -> Scheme {
    if ffi::paired_shuffle() {
        Scheme::Gnu
    } else if ffi::libcxx_order() {
        Scheme::Libcxx
    } else {
        Scheme::Native
    }
}

pub(crate) fn shuffle<T>(values: &mut [T]) -> Result<(), cxx::Exception> {
    seeded(values, ffi::shuffle_seed()?, host())
}

fn seeded<T>(values: &mut [T], seed: u32, scheme: Scheme) -> Result<(), cxx::Exception> {
    let len = values.len();
    if len < 2 {
        return Ok(());
    }
    if matches!(scheme, Scheme::Native) || len > u32::MAX as usize {
        let mut order: Vec<_> = (0..len).collect();
        ffi::native_shuffle(&mut order, seed)?;
        // order[destination] gives its source. Follow each cycle while
        // marking its completed destinations, without cloning entries.
        for start in 0..len {
            let mut slot = start;
            while order[slot] != start {
                let from = std::mem::replace(&mut order[slot], slot);
                values.swap(slot, from);
                slot = from;
            }
            order[slot] = slot;
        }
        return Ok(());
    }

    let mut engine = Mt19937::new(seed);
    if matches!(scheme, Scheme::Libcxx) {
        // libc++ fills from the front. Its distribution draws low bits
        // and retries for values outside the remaining suffix.
        for first in 0..len - 1 {
            let count = (len - first) as u32;
            let mask = u32::MAX >> (count - 1).leading_zeros();
            let offset = loop {
                let value = engine.word() & mask;
                if value < count {
                    break value as usize;
                }
            };
            values.swap(first, first + offset);
        }
    } else if len > 65535 {
        for i in 1..len {
            values.swap(i, engine.below(i as u32 + 1) as usize);
        }
    } else {
        // libstdc++ packs two successive Fisher-Yates choices into one
        // uniform draw when the square of the length fits in 32 bits.
        let mut i = 1;
        if len % 2 == 0 {
            values.swap(i, engine.below(2) as usize);
            i += 1;
        }
        while i < len {
            let radix = i + 2;
            let pair = engine.below(((i + 1) * radix) as u32) as usize;
            values.swap(i, pair / radix);
            values.swap(i + 1, pair % radix);
            i += 2;
        }
    }
    Ok(())
}

struct Mt19937 {
    words: [u32; 624],
    cursor: usize,
}

impl Mt19937 {
    fn new(seed: u32) -> Self {
        let mut words = [0; 624];
        words[0] = seed;
        for i in 1..words.len() {
            let x = words[i - 1];
            words[i] = (x ^ (x >> 30))
                .wrapping_mul(1812433253)
                .wrapping_add(i as u32);
        }
        Self { words, cursor: 0 }
    }

    // Twist only the word consumed by this draw. Small playlists usually
    // need very few words of the first cycle.
    fn word(&mut self) -> u32 {
        let i = self.cursor;
        self.cursor = (i + 1) % 624;
        let x = (self.words[i] & 0x8000_0000) | (self.words[self.cursor] & 0x7fff_ffff);
        let mut y = self.words[(i + 397) % 624] ^ (x >> 1);
        if x & 1 != 0 {
            y ^= 0x9908_b0df;
        }
        self.words[i] = y;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    // Multiply-high reduction with rejection of the incomplete interval.
    fn below(&mut self, bound: u32) -> u32 {
        loop {
            let product = u64::from(self.word()) * u64::from(bound);
            let low = product as u32;
            if low >= bound || low >= bound.wrapping_neg() % bound {
                return (product >> 32) as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libcxx_draws_from_the_remaining_suffix() {
        // Recorded from libc++ with std::mt19937 and std::shuffle.
        for (seed, expected) in [
            (0, &[4, 1, 5, 0, 2, 3][..]),
            (42, &[6, 4, 14, 13, 11, 9, 12, 5, 2, 1, 0, 15, 7, 10, 3, 8]),
            (u32::MAX, &[3, 0, 9, 7, 4, 11, 8, 6, 1, 12, 2, 10, 5]),
        ] {
            let mut actual = (0..expected.len()).collect::<Vec<_>>();
            seeded(&mut actual, seed, Scheme::Libcxx).unwrap();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn seeded_queue_and_background_order_matches_the_host() {
        for seed in [0, 1, 42, 5489, 0x87654321, u32::MAX] {
            for n in (0..=32).chain([127, 624, 1251, 16385, 65534, 65535, 65536, 65537]) {
                let mut expected = (0..n).collect::<Vec<usize>>();
                ffi::native_shuffle(&mut expected, seed).unwrap();
                for scheme in [Scheme::Native, host()] {
                    let mut actual = (0..n).collect::<Vec<_>>();
                    seeded(&mut actual, seed, scheme).unwrap();
                    assert!(actual == expected, "seed {seed}, size {n}, {scheme:?}");
                }
            }
        }
    }
}
