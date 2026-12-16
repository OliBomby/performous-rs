//! Preserve the original order of floating point additions. The built-in
//! effects, microphone palette and ordinary charts fit in the first
//! libstdc++ bucket array. No native map is needed for those banks.
use super::ffi;
use crate::library::ffi::Music as Files;
use std::borrow::Cow;

const BUCKETS: usize = 13;

fn gnu() -> bool {
    cfg!(all(target_endian = "little", target_pointer_width = "64"))
        && crate::platform::ffi::gnu_order()
}

// std::hash<string> in the 64-bit GNU builds, including MinGW. Names
// are UTF-8 bytes and may span several full words.
fn bucket(name: &str) -> u64 {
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
    (hash ^ (hash >> 47)) % BUCKETS as u64
}

// A new bucket goes to the front of the list. A collision goes to the
// front of that bucket's contiguous group. The first duplicate wins.
fn position<'a>(keys: impl Iterator<Item = &'a str>, name: &str) -> Option<usize> {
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

pub(super) fn stems(files: &Files) -> Result<Vec<usize>, cxx::Exception> {
    if !gnu() || files.stems.len() > BUCKETS {
        return ffi::native_order(files);
    }
    let mut indices: Vec<usize> = Vec::with_capacity(files.stems.len());
    for (i, track) in files.stems.iter().enumerate() {
        if track.file.is_empty() {
            continue;
        }
        let names = indices.iter().map(|&j| files.stems[j].name.as_str());
        if let Some(pos) = position(names, &track.name) {
            indices.insert(pos, i);
        }
    }
    Ok(indices)
}

pub(crate) fn microphone_columns(keys: Vec<String>) -> Result<Vec<String>, cxx::Exception> {
    if !gnu() || keys.len() > BUCKETS {
        return ffi::SampleOrder::columns(&keys);
    }
    let mut order = Vec::with_capacity(keys.len());
    for key in keys {
        if let Some(pos) = position(order.iter().map(String::as_str), &key) {
            order.insert(pos, key);
        }
    }
    Ok(order)
}

pub(crate) struct Effects {
    names: Vec<String>,
    native: cxx::UniquePtr<ffi::SampleOrder>,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            names: Vec::new(),
            native: cxx::UniquePtr::null(),
        }
    }
}

impl Effects {
    pub(super) fn insert(&mut self, name: &str) -> Result<Cow<'_, [String]>, cxx::Exception> {
        if self.native.is_null() && gnu() {
            let Some(pos) = position(self.names.iter().map(String::as_str), name) else {
                return Ok(Cow::Borrowed(&[]));
            };
            if self.names.len() < BUCKETS {
                self.names.insert(pos, name.to_owned());
                return Ok(Cow::Borrowed(&self.names));
            }
        }
        if self.native.is_null() {
            let mut native = ffi::sample_order()?;
            // A larger bank rehashes on its next insertion. Replaying the
            // current groups backwards rebuilds the exact list, including
            // any deletions, before handing it to the native growth policy.
            for old in self.names.iter().rev() {
                native.pin_mut().insert(old)?;
            }
            self.native = native;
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
    fn song_stems_and_microphone_columns_match_native_traversal() {
        let mut keys = Vec::new();
        let mut count = 0;
        for len in 0..=BUCKETS {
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
                assert_eq!(stems(&files).unwrap(), ffi::native_order(&files).unwrap());
                assert_eq!(
                    microphone_columns(keys.clone()).unwrap(),
                    ffi::SampleOrder::columns(&keys).unwrap()
                );
                count += 1;
            }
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
        assert_eq!(order.native.is_null(), gnu());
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
        assert!(!effects.native.is_null());
    }
}
