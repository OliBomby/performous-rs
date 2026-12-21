//! Preserve the original order of floating point additions, including
//! growth and removal of effects on GNU, libc++ and MSVC desktops.
#[cfg(target_pointer_width = "64")]
mod libcxx;
use crate::library::ffi::Music as Files;
use std::borrow::Cow;

use crate::platform::buckets::{Table, host, msvc_hash};

fn hash(table: Table, name: &str) -> u64 {
    let bytes = name.as_bytes();
    match table {
        Table::Msvc => msvc_hash(bytes),
        #[cfg(target_pointer_width = "32")]
        Table::Libcxx => column32(bytes, 0),
        #[cfg(target_pointer_width = "32")]
        Table::Gnu => column32(bytes, GNU_SEED),
        #[cfg(target_pointer_width = "64")]
        Table::Libcxx => libcxx::column(bytes, cfg!(performous_wide_hash)),
        #[cfg(target_pointer_width = "64")]
        Table::Gnu => gnu64_column(bytes),
    }
}

#[cfg(any(test, target_pointer_width = "32"))]
const GNU_SEED: u32 = 0xc70f_6907;

// GNU and libc++ use the same 32-bit string bucket calculation with
// different initial values. Both count bytes even for UTF-8 track names.
#[cfg(any(test, target_pointer_width = "32"))]
fn column32(name: &[u8], seed: u32) -> u64 {
    const M: u32 = 0x5bd1_e995;
    let mut column = seed ^ name.len() as u32;
    let (words, tail) = name.as_chunks::<4>();
    for word in words {
        let v = u32::from_le_bytes(*word).wrapping_mul(M);
        column = column.wrapping_mul(M) ^ (v ^ (v >> 24)).wrapping_mul(M);
    }
    if !tail.is_empty() {
        let mut last = [0; 4];
        last[..tail.len()].copy_from_slice(tail);
        column = (column ^ u32::from_le_bytes(last)).wrapping_mul(M);
    }
    column = (column ^ (column >> 13)).wrapping_mul(M);
    u64::from(column ^ (column >> 15))
}

#[cfg(target_pointer_width = "64")]
fn gnu64_column(name: &[u8]) -> u64 {
    const M: u64 = 0xc6a4_a793_5bd1_e995;
    let mut hash = 0xc70f_6907 ^ (name.len() as u64).wrapping_mul(M);
    let (words, tail) = name.as_chunks::<8>();
    for word in words {
        let v = u64::from_le_bytes(*word).wrapping_mul(M);
        hash ^= (v ^ (v >> 47)).wrapping_mul(M);
        hash = hash.wrapping_mul(M);
    }
    if !tail.is_empty() {
        let mut last = [0; 8];
        last[..tail.len()].copy_from_slice(tail);
        hash = (hash ^ u64::from_le_bytes(last)).wrapping_mul(M);
    }
    hash ^= hash >> 47;
    hash = hash.wrapping_mul(M);
    hash ^ (hash >> 47)
}

pub(super) fn stems(files: &Files) -> Result<Vec<usize>, crate::HostError> {
    let table = host();
    let stems = &files.stems;
    Ok(table.arrange(
        (0..stems.len()).filter(|&i| !stems[i].file.is_empty()),
        |&i| hash(table, &stems[i].name),
        |&a, &b| stems[a].name == stems[b].name,
    ))
}

pub(crate) fn microphone_columns(keys: Vec<String>) -> Result<Vec<String>, crate::HostError> {
    let table = host();
    Ok(table.arrange(keys.into_iter(), |s| hash(table, s), String::eq))
}

pub(crate) struct Effects {
    names: Vec<String>,
    table: Table,
    capacity: usize,
}

impl Default for Effects {
    fn default() -> Self {
        let table = host();
        Self {
            names: Vec::new(),
            table,
            capacity: table.initial(),
        }
    }
}

impl Effects {
    pub(super) fn insert(&mut self, name: &str) -> Result<Cow<'_, [String]>, crate::HostError> {
        let table = self.table;
        let hash_to = |n: usize| move |key: &str| hash(table, key) % n as u64;
        let Some(mut pos) = table.position(
            self.names.iter().map(String::as_str),
            name,
            hash_to(self.capacity),
            str::eq,
        ) else {
            return Ok(Cow::Borrowed(&[]));
        };
        if self.names.len() == self.capacity {
            self.capacity = table.next(self.capacity).expect("addressable table size");
            table.rehash(&mut self.names, self.capacity, |s| hash(table, s));
            let slot = hash_to(self.capacity);
            let wanted = slot(name);
            pos = self
                .names
                .iter()
                .position(|key| slot(key) == wanted)
                .unwrap_or_else(|| table.new_bucket(self.names.len()));
        }
        self.names.insert(pos, name.to_owned());
        Ok(Cow::Borrowed(&self.names))
    }

    pub(super) fn erase(&mut self, name: &str) -> Result<(), crate::HostError> {
        self.names.retain(|n| n != name);
        Ok(())
    }
}

#[cfg(target_pointer_width = "32")]
#[test]
fn short_track_names_use_the_target_library_columns() {
    let tracks = ["", "a", "ab", "abc", "abcd", "guitar", "音声"];
    assert_eq!(
        tracks.map(|s| hash(Table::Libcxx, s)),
        [
            0, 2456313694, 446775395, 324500635, 646393889, 904783502, 2696080515
        ]
    );
    assert_eq!(
        tracks.map(|s| hash(Table::Msvc, s)),
        [
            2166136261, 3826002220, 1294271946, 440920331, 3459545533, 2938588943, 1982582218
        ]
    );
}

#[test]
fn gnu32_track_names_keep_the_reference_mixing_order() {
    // Includes each trailing byte count, a UTF-8 track and a bucket collision.
    let names = [
        "", "a", "ab", "abc", "abcd", "guitar", "drums", "vocals", "音声", "bass", "keys",
    ];
    let actual = Table::Gnu.arrange(
        names.into_iter(),
        |s| column32(s.as_bytes(), GNU_SEED),
        PartialEq::eq,
    );
    assert_eq!(
        actual,
        [
            "bass", "音声", "vocals", "keys", "guitar", "abc", "ab", "drums", "abcd", "a", ""
        ]
    );
}

#[test]
fn msvc_stem_and_effect_order_keep_new_buckets_at_the_end() {
    let tracks = [
        "song", "bass", "guitar", "drums", "vocals", "keys", "drums_1", "drums_2", "drums_3",
        "drums_4", "guitar",
    ];
    let expected = if cfg!(target_pointer_width = "32") {
        [
            "song", "drums_1", "bass", "drums", "vocals", "drums_2", "guitar", "keys", "drums_3",
            "drums_4",
        ]
    } else {
        [
            "song", "drums_1", "drums", "bass", "vocals", "drums_2", "guitar", "keys", "drums_3",
            "drums_4",
        ]
    };
    let table = Table::Msvc;
    assert_eq!(
        table.arrange(tracks.into_iter(), |s| hash(table, s), PartialEq::eq),
        expected
    );
    let mut effects = Effects {
        table,
        names: Vec::new(),
        capacity: table.initial(),
    };
    for name in tracks {
        effects.insert(name).unwrap();
    }
    assert_eq!(effects.names, expected);
    effects.erase("drums").unwrap();
    effects.insert("drums").unwrap();
    assert_eq!(effects.names.len(), expected.len());
    assert!(effects.insert("drums").unwrap().is_empty());
}

#[cfg(all(test, performous_bridge))]
mod tests {
    use super::*;
    use crate::library::ffi::Stem;
    use crate::platform::tables::{ffi, stems as native_stems};
    #[test]
    fn track_names_match_the_linked_desktop_library() {
        let table = host();
        let mut name = String::new();
        for i in 0..=512 {
            assert_eq!(
                hash(table, &name),
                ffi::name_hash(&name),
                "length {}",
                name.len()
            );
            name.push(match i % 13 {
                0 => '音',
                1 => 'é',
                2 => '\0',
                _ => char::from(b'a' + (i % 26) as u8),
            });
        }
    }

    #[test]
    fn song_stems_and_microphone_columns_match_native_traversal() {
        let mut keys = Vec::new();
        let mut count = 0;
        for len in 0..=13 {
            keys.resize_with(len, String::new);
            for shift in 0..17 {
                for (i, name) in keys.iter_mut().enumerate() {
                    *name = format!("{}{}", "声".repeat(i % 4), (i * 37 + shift) % 19);
                }
                let mut files = Files::default();
                for (i, name) in keys.iter().enumerate() {
                    files.stems.push(Stem {
                        name: name.clone(),
                        file: if (i + shift) % 5 == 0 {
                            Vec::new()
                        } else {
                            vec![42]
                        },
                    });
                }
                assert_eq!(stems(&files).unwrap(), native_stems(&files).unwrap());
                assert_eq!(
                    microphone_columns(keys.clone()).unwrap(),
                    ffi::SampleOrder::columns(&keys).unwrap()
                );
                count += 1;
            }
        }
        // Exercise both sides of successive native rehash points. Empty
        // tracks and duplicate names must not count towards growth.
        for len in [
            14, 23, 24, 29, 30, 48, 60, 98, 128, 258, 542, 1110, 2358, 5088, 10273, 10274, 12853,
            12854, 30000, 64000,
        ] {
            let keys: Vec<_> = (0..len)
                .map(|i| format!("音声-{}", if i % 23 == 0 { 0 } else { i }))
                .collect();
            let files = Files {
                stems: keys
                    .iter()
                    .enumerate()
                    .map(|(i, name)| Stem {
                        name: name.clone(),
                        file: if i % 11 == 0 { vec![] } else { vec![1] },
                    })
                    .collect(),
            };
            assert!(stems(&files).unwrap() == native_stems(&files).unwrap());
            assert!(
                microphone_columns(keys.clone()).unwrap()
                    == ffi::SampleOrder::columns(&keys).unwrap()
            );
        }
        let keys = crate::playback::mic_names();
        assert_eq!(
            microphone_columns(keys.clone()).unwrap(),
            ffi::SampleOrder::columns(&keys).unwrap()
        );
        assert_eq!(count, 238);
    }

    #[test]
    fn built_in_effects_mix_bit_for_bit_like_the_desktop_bank() {
        use crate::playback::{Effect, MIX_RATE, stream};
        let samples = crate::game::samples();
        let mut order = Effects::default();
        let mut native = ffi::sample_order().unwrap();
        let mut expected = Vec::new();
        let mut actual = Vec::new();
        for sample in &samples {
            expected = native.pin_mut().insert(&sample.name).unwrap();
            actual = order.insert(&sample.name).unwrap().into_owned();
        }
        assert_eq!(order.names, expected);
        let mix = |keys: &[String]| {
            let mut pcm = [0.; 256];
            for key in keys {
                let id = samples
                    .iter()
                    .position(|sample| &sample.name == key)
                    .unwrap() as i32;
                let wave: [i16; 256] =
                    std::array::from_fn(|i| ((i as i32 + 3) * (id * 719 + 991)) as i16);
                let source = stream(1024, MIX_RATE);
                source.write(&wave, 0);
                let mut effect = Effect::default();
                effect.trigger();
                effect.render_effect(&source, &mut pcm, 73);
            }
            pcm.map(f32::to_bits)
        };
        let reference = mix(&expected);
        assert_eq!(reference, mix(&actual));
        actual.reverse();
        assert_ne!(reference, mix(&actual));
    }

    #[test]
    fn effect_bank_retains_live_groups_across_removal_and_growth() {
        let full = match host() {
            Table::Msvc => 64,
            Table::Gnu => 127,
            Table::Libcxx => 97,
        };
        let mut effects = Effects::default();
        let mut native = ffi::sample_order().unwrap();
        for n in 0..=full {
            let name = format!("sound-{n}");
            if n == 11 {
                effects.erase("sound-4").unwrap();
                native.pin_mut().erase("sound-4").unwrap();
            }
            effects.insert(&name).unwrap();
            native.pin_mut().insert(&name).unwrap();
        }
        assert_eq!(effects.names.len(), full);
        assert_eq!(
            native.pin_mut().insert("next").unwrap(),
            effects.insert("next").unwrap().as_ref()
        );
    }

    #[test]
    fn effect_sums_keep_the_native_order_through_reload_and_growth() {
        let mut effects = Effects::default();
        let mut native = ffi::sample_order().unwrap();
        let mut names: Vec<_> = crate::game::samples().into_iter().map(|s| s.name).collect();
        names.extend((0..50).map(|i| format!("FX-{i}")));
        for (i, name) in names.iter().enumerate() {
            let mut check = |effects: &mut Effects| {
                let expected = native.pin_mut().insert(name).unwrap();
                let actual = effects.insert(name).unwrap();
                assert_eq!(actual.as_ref(), expected);
            };
            check(&mut effects);
            check(&mut effects);
            if i % 5 == 1 {
                effects.erase(&names[i - 1]).unwrap();
                native.pin_mut().erase(&names[i - 1]).unwrap();
            }
        }
        assert!(!effects.names.is_empty());
    }
}
