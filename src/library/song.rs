//! Shared identity for the same chart in the library, preview, queue and stage.
use super::ffi::Chart;
use std::{
    ops::Deref,
    sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard},
};

/// Each publication has its own identity, even when a reload found an
/// identical filename. A queued song can outlive the entire scan.
#[derive(Clone, Default)]
pub struct Song(Option<Arc<RwLock<Chart>>>);

pub struct ChartRead<'a>(Read<'a>);

enum Read<'a> {
    Published(RwLockReadGuard<'a, Chart>),
    #[cfg(test)]
    Fixture(&'a Chart),
}

impl Deref for ChartRead<'_> {
    type Target = Chart;
    fn deref(&self) -> &Chart {
        match &self.0 {
            Read::Published(guard) => guard,
            #[cfg(test)]
            Read::Fixture(chart) => chart,
        }
    }
}

#[cfg(test)]
impl<'a> ChartRead<'a> {
    pub(crate) fn fixture(chart: &'a Chart) -> Self {
        Self(Read::Fixture(chart))
    }
}

impl Song {
    pub fn new(chart: Chart) -> Self {
        Self(Some(Arc::new(RwLock::new(chart))))
    }

    pub fn is_null(&self) -> bool {
        self.0.is_none()
    }

    pub fn same(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    // The catalog retains a strong reference for every indexed address.
    // It removes the key before releasing the corresponding reference.
    pub(crate) fn identity(&self) -> usize {
        self.0.as_ref().map_or(0, |p| Arc::as_ptr(p) as usize)
    }

    pub fn read(&self) -> Option<ChartRead<'_>> {
        let chart = self.0.as_ref()?;
        Some(ChartRead(Read::Published(
            chart.read().unwrap_or_else(|e| e.into_inner()),
        )))
    }

    // Only the active browser or stage edits a published chart. The
    // guard ends before running any further screen or queue operation.
    pub(crate) fn edit(&mut self) -> Option<RwLockWriteGuard<'_, Chart>> {
        self.0
            .as_ref()
            .map(|chart| chart.write().unwrap_or_else(|e| e.into_inner()))
    }
}

#[derive(Clone)]
pub struct Live {
    pub song: Song,
}

#[cfg(feature = "native-tests")]
impl Live {
    pub(super) fn song(&self) -> &Song {
        &self.song
    }
}

#[cfg(feature = "native-tests")]
pub(super) fn share_chart(chart: Chart) -> Box<Song> {
    Box::new(Song::new(chart))
}

#[cfg(feature = "native-tests")]
pub(super) struct WeakSong(std::sync::Weak<RwLock<Chart>>);

#[cfg(feature = "native-tests")]
impl Song {
    pub(super) fn draft(&mut self) -> &mut Chart {
        self.0
            .as_mut()
            .and_then(Arc::get_mut)
            .expect("A fixture must finish setup before publishing its chart")
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn is_broken(&self) -> bool {
        self.read().is_some_and(|chart| chart.is_broken())
    }
    pub(super) fn title(&self) -> String {
        self.read().expect("Missing song").info.title.clone()
    }
    pub(super) fn weak(&self) -> Box<WeakSong> {
        Box::new(WeakSong(
            self.0.as_ref().map(Arc::downgrade).unwrap_or_default(),
        ))
    }
}

#[cfg(feature = "native-tests")]
impl WeakSong {
    pub(super) fn expired(&self) -> bool {
        self.0.strong_count() == 0
    }
    pub(super) fn matches(&self, song: &Song) -> bool {
        Song(self.0.upgrade()).same(song)
    }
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
        assert!(stage.same(&queued));
        assert!(!stage.same(&other));
        stage.edit().unwrap().info.title = "Expanded".into();
        assert_eq!(queued.read().unwrap().info.title, "Expanded");
        assert!(other.read().unwrap().info.title.is_empty());
        let readers = std::thread::spawn(move || queued.read().unwrap().random_index);
        assert_eq!(readers.join().unwrap(), 17);
    }

    #[test]
    fn only_a_valid_selection_can_expose_a_chart() {
        let mut empty = Song::default();
        assert!(empty.read().is_none());
        assert!(empty.edit().is_none());
        let mut selected = Song::new(empty_chart(1));
        assert!(selected.edit().is_some());
        assert!(selected.read().is_some());
    }
}
