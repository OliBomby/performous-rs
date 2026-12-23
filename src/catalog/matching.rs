//! The original catalog scans matching byte lengths in ascending ID order.
//! Large groups often contain whole numbered albums. Index ASCII pairs while
//! preserving the exact sequence of ICU comparisons with non-ASCII records.
use super::Record;
use std::collections::HashMap;

const INDEX_AT: usize = 32;

#[derive(Default)]
pub(super) struct Group {
    pub(super) rows: Vec<usize>,
    index: Option<Box<Index>>,
}

#[derive(Default)]
struct Index {
    ascii: HashMap<Vec<u8>, smallvec::SmallVec<[usize; 1]>>,
    unicode: Vec<usize>,
}

fn position(rows: &[usize], records: &[Record], row: usize) -> usize {
    rows.partition_point(|&i| records[i].id < records[row].id)
}

impl Group {
    pub(super) fn insert(&mut self, records: &[Record], row: usize) {
        self.rows.insert(position(&self.rows, records, row), row);
        if let Some(index) = self.index.as_mut() {
            index.add(records, row);
        } else if self.rows.len() == INDEX_AT {
            let mut index = Box::<Index>::default();
            for &i in &self.rows {
                index.add(records, i);
            }
            self.index = Some(index);
        }
    }

    /// The optional ASCII match wins only after all lower Unicode IDs
    /// have been checked. A Unicode query can also match an ASCII row.
    pub(super) fn lookup(
        &self,
        records: &[Record],
        artist: &[u8],
        title: &[u8],
    ) -> (&[usize], Option<u32>) {
        if let Some(index) = &self.index
            && let Some(key) = key(artist, title)
        {
            let id = index.ascii.get(&key).and_then(|rows| {
                rows.iter()
                    .map(|&i| &records[i])
                    .find(|r| r.filename.is_empty())
                    .map(|r| r.id)
            });
            return (&index.unicode, id);
        }
        (&self.rows, None)
    }
}

impl Index {
    fn add(&mut self, records: &[Record], row: usize) {
        let record = &records[row];
        if let Some(pair) = key(record.artist.as_bytes(), record.title.as_bytes()) {
            let rows = self.ascii.entry(pair).or_default();
            rows.insert(position(rows, records, row), row);
        } else {
            self.unicode
                .insert(position(&self.unicode, records, row), row);
        }
    }
}

fn key(artist: &[u8], title: &[u8]) -> Option<Vec<u8>> {
    if !artist.is_ascii() || !title.is_ascii() {
        return None;
    }
    // Both field lengths are fixed within the group, including embedded NULs.
    let mut bytes = Vec::with_capacity(artist.len() + title.len());
    bytes.extend_from_slice(artist);
    bytes.extend_from_slice(title);
    bytes.make_ascii_lowercase();
    Some(bytes)
}
