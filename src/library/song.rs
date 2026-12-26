//! Shared identity for the same chart in the library, preview, queue and stage.
use super::types::Chart;
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Each publication has its own identity, even when a reload found an
/// identical filename. A queued song can outlive the entire scan.
#[derive(Clone)]
pub struct Song(Arc<RwLock<Chart>>);

impl PartialEq for Song {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Song {}

impl std::fmt::Debug for Song {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Song").field(&Arc::as_ptr(&self.0)).finish()
    }
}

pub type ChartRead<'a> = RwLockReadGuard<'a, Chart>;

impl Song {
    pub fn new(chart: Chart) -> Self {
        Self(Arc::new(RwLock::new(chart)))
    }

    // Only compare addresses while an owner is alive.
    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    pub fn read(&self) -> ChartRead<'_> {
        self.0.read().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn edit(&mut self) -> RwLockWriteGuard<'_, Chart> {
        self.0.write().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone)]
pub struct Live {
    /// Persistent catalog ID, retained with this snapshot even during a rescan.
    pub id: u32,
    pub song: Song,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::empty_chart;

    #[test]
    fn published_edits_follow_the_original_song_across_reloads() {
        let mut stage = Song::new(empty_chart(17));
        let queued = stage.clone();
        let other = Song::new(empty_chart(17));
        assert_eq!(stage, queued);
        assert_ne!(stage, other);
        stage.edit().info.title = "Expanded".into();
        assert_eq!(queued.read().info.title, "Expanded");
        assert!(other.read().info.title.is_empty());
        let readers = std::thread::spawn(move || queued.read().random_index);
        assert_eq!(readers.join().unwrap(), 17);
    }
}
