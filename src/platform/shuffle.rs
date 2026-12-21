//! Playlist and artwork shuffles each use a fresh MT19937 seed. They
//! never advance the CRT sequence used by instruments and the audio clock.
use std::io;

#[derive(Copy, Clone, Debug)]
enum Scheme {
    Gnu,
    GnuLegacy,
    Libcxx,
    Msvc,
    Msvc1451,
    #[cfg(any(all(test, performous_bridge), performous_native_shuffle))]
    Native,
}

fn host() -> Scheme {
    #[cfg(performous_native_shuffle)]
    {
        Scheme::Native
    }
    #[cfg(not(performous_native_shuffle))]
    if cfg!(performous_msvc_1451) {
        Scheme::Msvc1451
    } else if cfg!(performous_msvc) {
        Scheme::Msvc
    } else if cfg!(performous_libcxx) {
        Scheme::Libcxx
    } else if cfg!(performous_gnu_legacy) {
        Scheme::GnuLegacy
    } else {
        Scheme::Gnu
    }
}

fn seed() -> io::Result<u32> {
    #[cfg(windows)]
    {
        // SAFETY: The CRT writes one unsigned integer to the caller's
        // live output slot and never retains its address.
        #[allow(unsafe_code)]
        unsafe extern "C" {
            safe fn rand_s(value: &mut u32) -> i32;
        }
        let mut value = 0;
        if rand_s(&mut value) == 0 {
            Ok(value)
        } else {
            Err(io::Error::other("Cannot initialize shuffle"))
        }
    }
    #[cfg(not(windows))]
    {
        use io::Read;
        let mut bytes = [0; 4];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        Ok(u32::from_ne_bytes(bytes))
    }
}

pub(crate) fn shuffle<T>(values: &mut [T]) -> io::Result<()> {
    seeded(values, seed()?, host()).map_err(io::Error::other)
}

fn seeded<T>(values: &mut [T], seed: u32, scheme: Scheme) -> Result<(), crate::HostError> {
    let len = values.len();
    if len < 2 {
        return Ok(());
    }
    #[cfg(any(all(test, performous_bridge), performous_native_shuffle))]
    if matches!(scheme, Scheme::Native) {
        let mut order: Vec<_> = (0..len).collect();
        crate::platform::reference::ffi::native_shuffle(&mut order, seed)?;
        super::order::apply(values, order);
        return Ok(());
    }

    let mut engine = Mt19937::new(seed);
    if matches!(scheme, Scheme::Libcxx) {
        // libc++ fills from the front. Its distribution draws low bits
        // and retries for values outside the remaining suffix.
        for first in 0..len - 1 {
            let offset = engine.suffix((len - first) as u64) as usize;
            values.swap(first, first + offset);
        }
    } else if matches!(scheme, Scheme::Msvc | Scheme::Msvc1451) {
        for i in 1..len {
            let count = i as u64 + 1;
            let index = match scheme {
                Scheme::Msvc => engine.modulo(count),
                _ => engine.multiply(count),
            };
            values.swap(i, index as usize);
        }
    } else if len > 65535 {
        for i in 1..len {
            values.swap(i, engine.prefix(i as u64 + 1, scheme) as usize);
        }
    } else {
        // libstdc++ packs two successive Fisher-Yates choices into one
        // uniform draw when the square of the length fits in 32 bits.
        let mut i = 1;
        if len.is_multiple_of(2) {
            values.swap(i, engine.prefix(2, scheme) as usize);
            i += 1;
        }
        while i < len {
            let radix = i + 2;
            let pair = engine.prefix(((i + 1) * radix) as u64, scheme) as usize;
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

    // libc++ splits ranges wider than the MT word into two draws,
    // putting the shorter group of bits first.
    fn suffix(&mut self, count: u64) -> u64 {
        let bits = u64::BITS - (count - 1).leading_zeros();
        let high = if bits > 32 { bits / 2 } else { 0 };
        let low = bits - high;
        loop {
            let prefix = if high == 0 {
                0
            } else {
                u64::from(self.word()) & ((1 << high) - 1)
            };
            let value = (prefix << low) | (u64::from(self.word()) & ((1 << low) - 1));
            if value < count {
                return value;
            }
        }
    }

    fn double_word(&mut self) -> u64 {
        (u64::from(self.word()) << 32) | u64::from(self.word())
    }

    // Before MSVC 14.51 shuffle discarded the incomplete final interval
    // and used the remainder. Wider bounds consume the high word first.
    fn modulo(&mut self, count: u64) -> u64 {
        let single = count <= 1 << 32;
        let max = if single {
            u64::from(u32::MAX)
        } else {
            u64::MAX
        };
        let limit = max - (max % count + 1) % count;
        loop {
            let draw = if single {
                u64::from(self.word())
            } else {
                self.double_word()
            };
            if draw <= limit {
                return draw % count;
            }
        }
    }

    // Newer shuffles use the same multiply-high rule as the toolset's
    // uniform_int_distribution. Keep the 2^32 case to a single draw.
    fn multiply(&mut self, count: u64) -> u64 {
        if let Ok(bound) = u32::try_from(count) {
            return u64::from(self.below(bound));
        }
        if count == 1 << 32 {
            return u64::from(self.word());
        }
        loop {
            let product = u128::from(self.double_word()) * u128::from(count);
            if product as u64 >= count.wrapping_neg() % count {
                return (product >> 64) as u64;
            }
        }
    }

    // GNU upscales a draw for the high word with a full-width low
    // word, retrying both together when the result reaches the bound.
    fn prefix(&mut self, count: u64, scheme: Scheme) -> u64 {
        if let Ok(bound) = u32::try_from(count) {
            // libstdc++ 7 through 10 divided by the width of an equal
            // interval, rejecting leftover values at the high end.
            if matches!(scheme, Scheme::GnuLegacy) {
                let width = u32::MAX / bound;
                loop {
                    let draw = self.word();
                    if draw < width * bound {
                        return u64::from(draw / width);
                    }
                }
            }
            return self.below(bound).into();
        }
        let high = (count - 1) >> 32;
        if high == 0 {
            return self.word().into();
        }
        loop {
            let value = (self.prefix(high + 1, scheme) << 32) | u64::from(self.word());
            if value < count {
                return value;
            }
        }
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
    fn gnu_legacy_packed_draws_and_range_retries() {
        let mut order: Vec<_> = (0..1024).collect();
        seeded(&mut order, 0, Scheme::GnuLegacy).unwrap();
        assert_eq!(
            &order[..12],
            &[882, 396, 455, 362, 1015, 298, 89, 664, 849, 545, 658, 709]
        );
        let mut engine = Mt19937::new(42);
        let counts = [2, 3, (1 << 31) + 1, 1 << 32, (1 << 32) + 1, (1 << 63) + 1];
        assert_eq!(
            counts.map(|count| engine.prefix(count, Scheme::GnuLegacy)),
            [0, 2, 787846414, 3143890026, 669991378, 1844211772641153354]
        );
    }

    #[test]
    fn msvc_draws_once_per_prefix_with_the_selected_toolset() {
        for (scheme, expected) in [
            (
                Scheme::Msvc,
                [9, 0, 12, 6, 7, 8, 13, 15, 3, 14, 11, 2, 10, 1, 5, 4],
            ),
            (
                Scheme::Msvc1451,
                [13, 12, 2, 3, 10, 8, 14, 5, 6, 0, 7, 9, 11, 15, 1, 4],
            ),
        ] {
            let mut actual = (0..16).collect::<Vec<_>>();
            seeded(&mut actual, 42, scheme).unwrap();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn msvc_draw_width_and_retries_match_at_word_boundaries() {
        let mut old = Mt19937::new(42);
        let mut new = Mt19937::new(42);
        for n in 2..=16 {
            old.modulo(n);
            new.multiply(n);
        }
        let bounds = [(1 << 31) + 1, 1 << 32, (1 << 32) + 1, (1 << 63) + 1];
        assert_eq!(
            bounds.map(|n| old.modulo(n)),
            [1433267572, 2581769315, 2427540272, 1040609917868442369]
        );
        assert_eq!(
            bounds.map(|n| new.multiply(n)),
            [306804147, 3041148567, 2795544706, 520304958934221184]
        );
    }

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

    #[cfg(not(performous_native_shuffle))]
    #[test]
    #[cfg(performous_bridge)]
    fn large_uniform_ranges_match_the_desktop_distribution() {
        for seed in [0, 1, 42, 5489, 0x87654321, u32::MAX] {
            for bits in 1..=62 {
                for count in [(1u64 << bits) + 1, 1u64 << bits, (1u64 << bits) * 2 - 1] {
                    let expected = crate::platform::reference::ffi::native_choice(seed, count);
                    let mut engine = Mt19937::new(seed);
                    let actual = if cfg!(performous_msvc) {
                        engine.multiply(count)
                    } else if cfg!(performous_libcxx) {
                        engine.suffix(count)
                    } else {
                        engine.prefix(count, host())
                    };
                    assert_eq!(actual, expected, "seed {seed}, count {count}");
                }
            }
        }
    }

    #[test]
    #[cfg(performous_bridge)]
    fn seeded_queue_and_background_order_matches_the_host() {
        for seed in [0, 1, 42, 5489, 0x87654321, u32::MAX] {
            for n in (0..=32).chain([127, 624, 1251, 16385, 65534, 65535, 65536, 65537]) {
                let mut expected = (0..n).collect::<Vec<usize>>();
                crate::platform::reference::ffi::native_shuffle(&mut expected, seed).unwrap();
                for scheme in [Scheme::Native, host()] {
                    let mut actual = (0..n).collect::<Vec<_>>();
                    seeded(&mut actual, seed, scheme).unwrap();
                    assert!(actual == expected, "seed {seed}, size {n}, {scheme:?}");
                }
            }
        }
    }
}
