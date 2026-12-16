//! Preserve the original order of floating point additions, including
//! growth and removal of effects on both GNU and libc++ desktops.
mod libcxx;
use super::ffi;
use crate::library::ffi::Music as Files;
use std::borrow::Cow;

use crate::platform::buckets::{Table, host, position};

// Test the linked library, since its short-name ABI can differ from
// the build headers. Use the native operation on an unknown host.
fn libcxx_wide() -> Option<bool> {
    static WIDE: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    *WIDE.get_or_init(|| {
        if !cfg!(all(target_endian = "little", target_pointer_width = "64")) {
            return None;
        }
        let main = ffi::name_hash("MAIN");
        [false, true].into_iter().find(|&variant| {
            libcxx::column(b"MAIN", variant) == main
                && libcxx::column(b"background", variant) == ffi::name_hash("background")
        })
    })
}

fn hash(table: Table, name: &str) -> u64 {
    if table == Table::Libcxx {
        return libcxx_wide().map_or_else(
            || ffi::name_hash(name),
            |wide| libcxx::column(name.as_bytes(), wide),
        );
    }
    // std::hash<string> in the 64-bit GNU builds, including MinGW.
    const M: u64 = 0xc6a4_a793_5bd1_e995;
    let mut hash = 0xc70f_6907 ^ (name.len() as u64).wrapping_mul(M);
    let (words, tail) = name.as_bytes().as_chunks::<8>();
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

// Only the platform container order is native on unsupported hosts.
// Never pass filenames or chart storage to the ordering adapter.
fn native_stems(files: &Files) -> Result<Vec<usize>, cxx::Exception> {
    let keys: Vec<_> = files
        .stems
        .iter()
        .enumerate()
        .filter(|(_, stem)| !stem.file.is_empty())
        .map(|(index, stem)| ffi::MixKey {
            name: &stem.name,
            index,
        })
        .collect();
    ffi::native_order(&keys)
}

pub(super) fn stems(files: &Files) -> Result<Vec<usize>, cxx::Exception> {
    let Some(table) = host().filter(|order| order.supports(files.stems.len())) else {
        return native_stems(files);
    };
    let stems = &files.stems;
    Ok(table.arrange(
        (0..stems.len()).filter(|&i| !stems[i].file.is_empty()),
        |&i| hash(table, &stems[i].name),
        |&a, &b| stems[a].name == stems[b].name,
    ))
}

pub(crate) fn microphone_columns(keys: Vec<String>) -> Result<Vec<String>, cxx::Exception> {
    let Some(table) = host().filter(|order| order.supports(keys.len())) else {
        return ffi::SampleOrder::columns(&keys);
    };
    Ok(table.arrange(keys.into_iter(), |s| hash(table, s), String::eq))
}

pub(crate) struct Effects {
    names: Vec<String>,
    table: Option<Table>,
    capacity: usize,
    native: cxx::UniquePtr<ffi::SampleOrder>,
}

impl Default for Effects {
    fn default() -> Self {
        let table = host();
        Self {
            names: Vec::new(),
            table,
            capacity: table.map_or(0, Table::initial),
            native: cxx::UniquePtr::null(),
        }
    }
}

impl Effects {
    pub(super) fn insert(&mut self, name: &str) -> Result<Cow<'_, [String]>, cxx::Exception> {
        if self.native.is_null()
            && let Some(table) = self.table
        {
            let hash_to = |n: usize| move |key: &str| hash(table, key) % n as u64;
            let Some(mut pos) = position(
                self.names.iter().map(String::as_str),
                name,
                hash_to(self.capacity),
                str::eq,
            ) else {
                return Ok(Cow::Borrowed(&[]));
            };
            if self.names.len() == self.capacity
                && let Some(size) = table.next(self.capacity)
            {
                table.rehash(&mut self.names, size, |s| hash(table, s));
                self.capacity = size;
                let slot = hash_to(size);
                let wanted = slot(name);
                pos = self
                    .names
                    .iter()
                    .position(|key| slot(key) == wanted)
                    .unwrap_or(0);
            }
            if self.names.len() < self.capacity {
                self.names.insert(pos, name.to_owned());
                return Ok(Cow::Borrowed(&self.names));
            }
        }
        if self.native.is_null() {
            self.native = ffi::sample_order(&self.names)?;
            self.names = Vec::new();
        }
        self.native.pin_mut().insert(name).map(Cow::Owned)
    }

    pub(super) fn erase(&mut self, name: &str) -> Result<(), cxx::Exception> {
        if let Some(native) = self.native.as_mut() {
            return native.erase(name);
        }
        self.names.retain(|n| n != name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::ffi::Stem;
    #[test]
    fn track_names_match_the_linked_desktop_library() {
        let Some(table) = host() else { return };
        if table == Table::Libcxx
            && cfg!(all(target_endian = "little", target_pointer_width = "64"))
        {
            assert!(libcxx_wide().is_some());
        }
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
            12854,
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
                ..Files::default()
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
        let mut native = ffi::sample_order(&[]).unwrap();
        let mut expected = Vec::new();
        let mut actual = Vec::new();
        for sample in &samples {
            expected = native.pin_mut().insert(&sample.name).unwrap();
            actual = order.insert(&sample.name).unwrap().into_owned();
        }
        assert_eq!(order.native.is_null(), host().is_some());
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
    fn native_bank_restores_the_live_groups_before_growing() {
        let full = match host() {
            Some(Table::Gnu) => 127,
            Some(Table::Libcxx) => 97,
            None => return,
        };
        let mut effects = Effects::default();
        let mut native = ffi::sample_order(&[]).unwrap();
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
        let mut restored = ffi::sample_order(&effects.names).unwrap();
        assert_eq!(
            native.pin_mut().insert("next").unwrap(),
            restored.pin_mut().insert("next").unwrap()
        );
    }

    #[test]
    fn effect_sums_keep_the_native_order_through_reload_and_growth() {
        let mut effects = Effects::default();
        let mut native = ffi::sample_order(&[]).unwrap();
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
        assert_eq!(effects.native.is_null(), host().is_some());
    }
}
