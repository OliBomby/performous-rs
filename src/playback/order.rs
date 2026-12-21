//! Preserve the original order of floating point additions, including
//! growth and removal of effects on GNU, libc++ and MSVC desktops.
#[cfg(target_pointer_width = "64")]
mod libcxx;
use crate::library::types::Music as Files;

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
        Table::Libcxx => libcxx::column(bytes),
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

pub(super) fn stems(files: &Files) -> Vec<usize> {
    let table = host();
    let stems = &files.stems;
    table.arrange(
        (0..stems.len()).filter(|&i| !stems[i].file.is_empty()),
        |&i| hash(table, &stems[i].name),
        |&a, &b| stems[a].name == stems[b].name,
    )
}

pub(crate) fn microphone_columns(keys: Vec<String>) -> Vec<String> {
    let table = host();
    table.arrange(keys.into_iter(), |s| hash(table, s), String::eq)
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
    pub(super) fn insert(&mut self, name: &str) -> Option<&[String]> {
        let table = self.table;
        let hash_to = |n: usize| move |key: &str| hash(table, key) % n as u64;
        let mut pos = table.position(
            self.names.iter().map(String::as_str),
            name,
            hash_to(self.capacity),
            str::eq,
        )?;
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
        Some(&self.names)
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
    for (i, name) in tracks.iter().enumerate() {
        let first = !tracks[..i].contains(name);
        assert_eq!(effects.insert(name).is_some(), first);
    }
    assert_eq!(effects.names, expected);
}
