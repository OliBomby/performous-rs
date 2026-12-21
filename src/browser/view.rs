//! Filter a scan snapshot in traversal order. Re-sorting an existing
//! snapshot must use the previous on-screen order to break ties.
use super::{
    Browser, Chart, Key, Order,
    ffi::{Live, SongAccess},
};
use crate::settings::ffi::Item;
use std::sync::Arc;

impl Order {
    fn tag(self, chart: &Chart) -> &[u8] {
        match self {
            Self::Title => chart.cache.by_title(),
            Self::Artist => chart.cache.by_artist(),
            Self::Edition => chart.info.edition.as_bytes(),
            Self::Genre => chart.info.genre.as_bytes(),
            Self::Language => chart.info.language.as_bytes(),
            Self::Creator => chart.info.creator.as_bytes(),
            _ => &[],
        }
    }
}

impl Browser {
    pub fn rows(&self) -> &[Live] {
        &self.rows
    }

    pub(super) fn selection(&self) -> Option<&crate::library::Song> {
        self.song_at(self.target)
    }

    pub(super) fn song_at(&self, index: usize) -> Option<&crate::library::Song> {
        self.visible
            .get(index)
            .and_then(|&row| self.rows.get(row))
            .map(|live| &live.song)
    }

    pub(crate) fn playlist_song(&self, draw: impl FnOnce() -> i32) -> Option<crate::library::Song> {
        let count = self.visible.len();
        if count == 0 {
            return None;
        }
        self.song_at(draw() as usize % count).cloned()
    }

    #[cfg(feature = "native-tests")]
    pub(super) fn selected_copy(&self) -> Box<crate::library::Song> {
        Box::new(self.selected())
    }

    pub fn selected(&self) -> crate::library::Song {
        self.selection()
            .cloned()
            .unwrap_or_else(crate::library::Song::default)
    }

    pub fn update(&mut self, access: &SongAccess<'_>) -> Result<(), String> {
        if self.refresh_due(access.store.changed()) {
            self.refresh(access)?;
        }
        if self.first_update() {
            self.navigate(0, false);
        }
        Ok(())
    }

    pub fn refresh(&mut self, access: &SongAccess<'_>) -> Result<(), String> {
        self.begin_filter();
        let rows = access.store.read_changes();
        let rows = if self.filter.is_empty() && self.kind() == 0 {
            rows
        } else {
            // A failed search must include any new publications without
            // acknowledging their change flag.
            self.filter_rows(&rows, access)
                .map(Arc::new)
                .unwrap_or_else(|_| access.store.snapshot())
        };
        // Keep the previous rows alive until the new order is committed.
        // Selection follows the same live song even across duplicate roots.
        self.sort_rows(&rows, &self.selected(), access, true, false)?;
        self.rows = rows;
        Ok(())
    }

    pub fn sort_view(&mut self, access: &SongAccess<'_>, descending: bool) -> Result<(), String> {
        let selected = self.selected();
        let rows = Arc::clone(&self.rows);
        self.sort_rows(&rows, &selected, access, false, descending)
    }

    fn filter_rows(
        &self,
        rows: &[Live],
        access: &SongAccess<'_>,
    ) -> Result<Vec<Live>, Box<dyn std::error::Error>> {
        let mut search = crate::encoding::Matcher::new(access.text(), &self.filter)?;
        let mut paths = if self.filter.is_empty() {
            None
        } else {
            Some(crate::assets::log_paths(
                &crate::assets::locations().base.bytes,
            )?)
        };
        let mut text = Vec::new();
        let mut matches = |song: &Chart| -> Result<bool, Box<dyn std::error::Error>> {
            if self.kind() != 0 && !self.accepts(song) {
                return Ok(false);
            }
            let Some(paths) = paths.as_mut() else {
                return Ok(true);
            };
            song.info
                .search_text_into(&paths.label(&song.folder)?, &mut text);
            Ok(search.matches(&text)?)
        };
        let mut selected = Vec::new();
        for row in rows {
            if let Some(song) = row.song.read()
                && matches(&song)?
            {
                selected.push(row.clone());
            }
        }
        Ok(selected)
    }

    fn keys<'a>(
        &self,
        count: usize,
        refresh: bool,
        make: impl Fn(usize) -> Key<'a>,
    ) -> Vec<Key<'a>> {
        if refresh {
            (0..count).map(make).collect()
        } else {
            self.visible.iter().copied().map(make).collect()
        }
    }

    fn sort_rows(
        &mut self,
        rows: &[Live],
        selected: &crate::library::Song,
        access: &SongAccess<'_>,
        refresh: bool,
        descending: bool,
    ) -> Result<(), String> {
        if !refresh && rows.len() != self.visible.len() {
            return Err("Song list changed during sorting".into());
        }
        let mode = self.order();
        if matches!(
            mode,
            Order::Title
                | Order::Artist
                | Order::Edition
                | Order::Genre
                | Order::Language
                | Order::Creator
        ) {
            let sensitive = access
                .text()
                .settings()
                .read("game/case-sorting", Item::flag)?;
            #[cfg(not(feature = "native-tests"))]
            crate::collation::set_strength(sensitive);
            #[cfg(feature = "native-tests")]
            access
                .charts
                .set_strength(sensitive)
                .map_err(|e| e.to_string())?;
        }
        // Text keys borrow the chart until sorting finishes. Numeric sorts
        // take short reads only when they actually need chart fields.
        let charts: Vec<_> = if matches!(
            mode,
            Order::Score | Order::MostSung | Order::Random | Order::FileTime
        ) {
            Vec::new()
        } else {
            rows.iter().map(|row| row.song.read()).collect()
        };
        let mut keys = self.keys(rows.len(), refresh, |index| {
            let mut key = Key {
                index,
                selected: false,
                number: 0,
                text: &[],
            };
            let handle = &rows[index].song;
            key.selected = !selected.is_null() && selected.same(handle);
            match mode {
                Order::Random => {
                    key.number = handle.read().map_or(0, |song| i64::from(song.random_index))
                }
                Order::FileTime | Order::MostSung | Order::Score => (),
                Order::Path => {
                    if let Some(song) = charts[index].as_deref() {
                        key.number = 1;
                        key.text = &song.folder
                    }
                }
                _ => {
                    if let Some(song) = charts[index].as_deref() {
                        key.text = mode.tag(song)
                    }
                }
            }
            key
        });
        match mode {
            Order::Score | Order::MostSung if !keys.is_empty() => {
                let book = access.book;
                let level = access
                    .text()
                    .settings()
                    .read("game/difficulty", Item::count)
                    .ok();
                for key in &mut keys {
                    let song = &rows[key.index].song;
                    if let Some(level) = level {
                        key.number = if mode == Order::Score {
                            i64::from(book.live_top(song, level).unwrap_or_default())
                        } else {
                            book.live_count(song, level).unwrap_or_default() as i64
                        };
                    }
                }
            }
            Order::FileTime => {
                for key in &mut keys {
                    if let Some(song) = rows[key.index].song.read() {
                        key.number =
                            crate::library::sort_time(&song.folder).map_err(|e| e.to_string())?;
                    }
                }
                // Capture all timestamps before waking the asynchronous logger.
                log_times(rows, &keys).map_err(|e| e.to_string())?;
            }
            #[cfg(all(windows, target_env = "gnu"))]
            Order::Path => {
                let ranks = crate::platform::paths::order(
                    keys.iter().map(|key| (key.number != 0).then_some(key.text)),
                )?;
                self.store(ranks.into_iter().map(|i| &keys[i]), descending);
                return Ok(());
            }
            #[cfg(all(windows, not(target_env = "gnu")))]
            Order::Path => super::ffi::sort_paths(&mut keys).map_err(|e| e.to_string())?,
            _ => {}
        }
        self.arrange(&mut keys, descending);
        Ok(())
    }
}

fn log_times(rows: &[Live], keys: &[Key<'_>]) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        assets,
        logging::{
            ffi::{Level, System},
            record,
        },
    };
    use std::io::Write;
    let base = &assets::locations().base.bytes;
    let mut names = assets::log_paths(base)?;
    let mut message = Vec::new();
    for key in keys {
        let Some(song) = rows[key.index].song.read() else {
            continue;
        };
        let name = names.label(&song.folder)?;
        message.clear();
        message.extend_from_slice(b"Song file=");
        message.extend_from_slice(&name);
        write!(message, ", time since last write={}", key.number)?;
        record(System::SONGS, Level::Debug, &message);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::new_browser;
    use crate::library::empty_chart;

    #[test]
    fn search_scratch_drops_the_previous_song_and_keeps_raw_folder_bytes() {
        let mut song = empty_chart(0);
        song.info.title = "Résumé".into();
        song.info.artist = "Performer".into();
        let mut bytes = Vec::new();
        song.info.search_text_into(b"folder/\xff", &mut bytes);
        assert_eq!(bytes, b"R\xc3\xa9sum\xc3\xa9\nPerformer\n\n\nfolder/\xff");
        let capacity = bytes.capacity();
        song.info.title.clear();
        song.info.search_text_into(b"new", &mut bytes);
        assert_eq!(bytes, b"\nPerformer\n\n\nnew");
        assert_eq!(bytes.capacity(), capacity);
    }

    #[test]
    fn chart_keys_use_collated_names_and_original_tags() {
        let mut chart = empty_chart(-17);
        chart.info.title = "The Song".into();
        chart.collate(b"Artist", b"Song,The", b"dir\0song");
        chart.info.edition = "Vol. 2".into();
        chart.info.genre = "Pop".into();
        chart.info.language = "Español".into();
        chart.info.creator = "Júlia".into();
        for (order, text) in [
            (Order::Title, "Song,The__Artist__dir\0song"),
            (Order::Artist, "Artist__Song,The__dir\0song"),
            (Order::Edition, "Vol. 2"),
            (Order::Genre, "Pop"),
            (Order::Language, "Español"),
            (Order::Creator, "Júlia"),
        ] {
            assert_eq!(order.tag(&chart), text.as_bytes());
        }
    }

    #[test]
    fn playlist_draw_uses_visible_order_and_skips_random_on_empty_lists() {
        let mut browser = new_browser(0);
        assert!(
            browser
                .playlist_song(|| panic!("unexpected draw"))
                .is_none()
        );
        for index in 0..4 {
            Arc::make_mut(&mut browser.rows).push(Live {
                song: crate::library::Song::new(empty_chart(index)),
            });
        }
        browser.visible = vec![3, 0, 2];
        assert_eq!(
            browser
                .playlist_song(|| 7)
                .unwrap()
                .read()
                .unwrap()
                .random_index,
            0
        );
        assert_eq!(
            browser
                .playlist_song(|| 3)
                .unwrap()
                .read()
                .unwrap()
                .random_index,
            3
        );
        assert_eq!(
            browser
                .playlist_song(|| 5)
                .unwrap()
                .read()
                .unwrap()
                .random_index,
            2
        );
    }

    #[test]
    fn refresh_uses_scan_order_and_resort_uses_the_previous_screen_order() {
        let mut browser = new_browser(0);
        let mut numbers = [19, 3, 10, 4];
        let key = |n: &[i64; 4], i: usize| Key {
            index: i,
            selected: i == 0 || i == 1,
            number: n[i],
            text: &[],
        };
        let mut keys = browser.keys(numbers.len(), true, |i| key(&numbers, i));
        browser.arrange(&mut keys, false);
        assert_eq!(browser.visible(), [1, 3, 2, 0]);
        numbers.fill(0);
        keys = browser.keys(numbers.len(), false, |i| key(&numbers, i));
        browser.arrange(&mut keys, true);
        assert_eq!(browser.visible(), [0, 2, 3, 1]);
        assert_eq!(browser.target(), 0);
        keys = browser.keys(2, true, |i| key(&numbers, i));
        browser.arrange(&mut keys, false);
        assert_eq!(browser.visible(), [0, 1]);
        keys = browser.keys(0, true, |i| key(&numbers, i));
        browser.arrange(&mut keys, false);
        assert!(browser.visible().is_empty());
        assert_eq!(browser.target(), 0);
    }
}
