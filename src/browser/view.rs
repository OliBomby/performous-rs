//! Filter a scan snapshot in traversal order. Re-sorting an existing
//! snapshot must use the previous on-screen order to break ties.
use super::{
    Browser, Chart, Key, Order,
    types::{Live, SongAccess},
};
use crate::settings::types::Item;
use std::sync::Arc;

impl Order {
    fn sort_key(self, chart: &Chart, sort: &mut crate::collation::SortKeys) -> Vec<u8> {
        let cache = &chart.cache;
        let mut bytes = Vec::new();
        if matches!(self, Self::Title | Self::Artist) {
            let artist = &cache.by_artist()[..cache.artist_len];
            let title = &cache.by_title()[..cache.title_len];
            let fields = if self == Self::Title {
                [title, artist]
            } else {
                [artist, title]
            };
            for field in fields {
                sort.append(&mut bytes, field);
            }
            bytes.extend_from_slice(chart.filename_bytes());
        } else {
            sort.append(&mut bytes, self.tag(chart));
        }
        bytes
    }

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

    pub(crate) fn selection(&self) -> Option<&crate::library::Song> {
        self.song_at(self.target)
    }

    pub(super) fn song_at(&self, index: usize) -> Option<&crate::library::Song> {
        self.visible
            .get(index)
            .and_then(|&row| self.rows.get(row))
            .map(|live| &live.song)
    }

    pub(crate) fn playlist_song(
        &self,
        draw: impl FnOnce(std::ops::Range<usize>) -> usize,
    ) -> Option<crate::library::Song> {
        let playable: Vec<_> = self
            .visible
            .iter()
            .filter_map(|&row| self.rows.get(row).map(|entry| &entry.song))
            .filter(|song| song.read().status != crate::library::types::LoadStatus::ParserError)
            .collect();
        if playable.is_empty() {
            return None;
        }
        playable.get(draw(0..playable.len())).copied().cloned()
    }

    pub(crate) fn update(&mut self, access: &SongAccess<'_>) -> Result<(), String> {
        if self.refresh_due(access.store.changed()) {
            self.refresh(access)?;
        }
        if self.first_update() {
            self.navigate(0, false);
        }
        Ok(())
    }

    pub(crate) fn refresh(&mut self, access: &SongAccess<'_>) -> Result<(), String> {
        self.begin_filter();
        let rows = access.store.read_changes();
        let rows = if self.filter.is_empty() && self.kind() == 0 {
            rows
        } else {
            // A failed search must include any new publications without
            // acknowledging their change flag.
            matching_rows(
                &rows,
                &self.filter,
                |song| self.accepts(song),
                |i, _| rows[i].clone(),
            )
            .map(Arc::new)
            .unwrap_or_else(|_| access.store.snapshot())
        };
        // Keep the previous rows alive until the new order is committed.
        // Selection follows the same live song even across duplicate roots.
        self.sort_rows(&rows, access, true, false)?;
        self.rows = rows;
        Ok(())
    }

    pub(crate) fn sort_view(
        &mut self,
        access: &SongAccess<'_>,
        descending: bool,
    ) -> Result<(), String> {
        let rows = Arc::clone(&self.rows);
        self.sort_rows(&rows, access, false, descending)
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
        access: &SongAccess<'_>,
        refresh: bool,
        descending: bool,
    ) -> Result<(), String> {
        if !refresh && rows.len() != self.visible.len() {
            return Err("Song list changed during sorting".into());
        }
        let selected = self.selection();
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
                .charts
                .settings()
                .read("game/case-sorting", Item::flag)?;
            crate::collation::set_strength(sensitive);
            let mut sort = crate::collation::SortKeys::new();
            let mut keys = self.keys(rows.len(), refresh, |index| Key {
                index,
                selected: selected == Some(&rows[index].song),
                number: 0,
                text: &[],
            });
            keys.sort_by_cached_key(|key| mode.sort_key(&rows[key.index].song.read(), &mut sort));
            self.store(keys.iter(), descending);
            return Ok(());
        }
        let charts: Vec<_> = if mode == Order::Path {
            rows.iter().map(|row| row.song.read()).collect()
        } else {
            Vec::new()
        };
        let mut keys = self.keys(rows.len(), refresh, |index| {
            let mut key = Key {
                index,
                selected: false,
                number: 0,
                text: &[],
            };
            let handle = &rows[index].song;
            key.selected = selected == Some(handle);
            match mode {
                Order::Random => key.number = i64::from(handle.read().random_index),
                Order::FileTime | Order::MostSung | Order::Score => (),
                Order::Path => {
                    key.text = charts[index].folder_bytes();
                }
                _ => unreachable!("text fields were sorted above"),
            }
            key
        });
        match mode {
            Order::Score | Order::MostSung if !keys.is_empty() => {
                let book = access.book;
                let level = access
                    .charts
                    .settings()
                    .read("game/difficulty", Item::count)?;
                for key in &mut keys {
                    let row = &rows[key.index];
                    key.number = if mode == Order::Score {
                        i64::from(book.live_top(row, level))
                    } else {
                        book.live_count(row, level) as i64
                    };
                }
            }
            Order::FileTime => {
                for key in &mut keys {
                    key.number = crate::library::sort_time(&rows[key.index].song.read().folder)
                        .map_err(|e| e.to_string())?;
                }
                // Capture all timestamps before waking the asynchronous logger.
                log_times(rows, &keys).map_err(|e| e.to_string())?;
            }
            #[cfg(windows)]
            Order::Path => {
                let ranks = crate::platform::paths::order(keys.iter().map(|key| Some(key.text)))?;
                self.store(ranks.into_iter().map(|i| &keys[i]), descending);
                return Ok(());
            }
            _ => {}
        }
        self.arrange(&mut keys, descending);
        Ok(())
    }
}

fn matching_rows<T>(
    rows: &[Live],
    query: &str,
    accepts: impl Fn(&Chart) -> bool,
    mut project: impl FnMut(usize, &Chart) -> T,
) -> crate::graph::AssetResult<Vec<T>> {
    let mut filter = if query.is_empty() {
        None
    } else {
        Some((
            crate::encoding::Matcher::new(query)?,
            crate::assets::LogPaths::new(&crate::assets::locations().base),
        ))
    };
    let mut text = Vec::new();
    let mut matches = |song: &Chart| -> Result<bool, Box<dyn std::error::Error>> {
        if !accepts(song) {
            return Ok(false);
        }
        let Some((search, paths)) = filter.as_mut() else {
            return Ok(true);
        };
        song.info
            .search_text_into(&paths.label(song.folder_bytes())?, &mut text);
        Ok(search.matches(&text)?)
    };
    let mut selected = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let song = row.song.read();
        if matches(&song)? {
            selected.push(project(i, &song));
        }
    }
    Ok(selected)
}

// Only the HTTP worker owns this order. A weak reference identifies the
// publication without pinning a retired library between requests.
#[cfg(feature = "webserver")]
#[derive(Default)]
pub(crate) struct WebView {
    source: std::sync::Weak<Vec<Live>>,
    revision: usize,
    filter: String,
    order: Option<Order>,
    descending: bool,
    visible: Vec<usize>,
}

#[cfg(feature = "webserver")]
impl WebView {
    pub(crate) fn invalidate(&mut self) {
        self.source = std::sync::Weak::new();
    }

    pub(crate) fn indices(
        &mut self,
        rows: &Arc<Vec<Live>>,
        query: &str,
        requested: &super::types::WebOrder,
    ) -> crate::graph::AssetResult<&[usize]> {
        let (order, descending) = if requested.valid {
            (requested.order, requested.descending)
        } else {
            (self.order.unwrap_or(Order::Title), self.descending)
        };
        let source = Arc::downgrade(rows);
        let revision = crate::collation::revision();
        if self.revision == revision
            && self.source.ptr_eq(&source)
            && self.filter == query
            && self.order == Some(order)
            && self.descending == descending
        {
            return Ok(&self.visible);
        }

        // Copy just the matching sort keys. Never keep chart read guards
        // through a sort, since gameplay can load or unload their notes.
        let mut sort = crate::collation::SortKeys::new();
        let mut keys = matching_rows(
            rows,
            query,
            |_| true,
            |i, song| (i, order.sort_key(song, &mut sort)),
        )?;
        keys.sort_by(|a, b| a.1.cmp(&b.1));
        if descending {
            keys.reverse();
        }
        self.visible.clear();
        self.visible.extend(keys.into_iter().map(|(i, _)| i));
        self.revision = revision;
        self.source = source;
        query.clone_into(&mut self.filter);
        self.order = Some(order);
        self.descending = descending;
        Ok(&self.visible)
    }
}

fn log_times(rows: &[Live], keys: &[Key<'_>]) -> Result<(), Box<dyn std::error::Error>> {
    use crate::{
        assets,
        logging::{
            record,
            types::{Level, System},
        },
    };
    use std::io::Write;
    let base = &assets::locations().base;
    let mut names = assets::LogPaths::new(base);
    let mut message = Vec::new();
    for key in keys {
        let song = rows[key.index].song.read();
        let name = names.label(song.folder_bytes())?;
        message.clear();
        message.extend_from_slice(b"Song file=");
        message.extend_from_slice(&name);
        write!(message, ", time since last write={}", key.number)?;
        record(System::Songs, Level::Debug, &message);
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
                .playlist_song(|_| panic!("unexpected draw"))
                .is_none()
        );
        for index in 0..4 {
            Arc::make_mut(&mut browser.rows).push(Live {
                id: 0,
                song: crate::library::Song::new(empty_chart(index)),
            });
        }
        browser.visible = vec![3, 0, 2];
        assert_eq!(
            browser
                .playlist_song(|range| {
                    assert_eq!(range, 0..3);
                    1
                })
                .unwrap()
                .read()
                .random_index,
            0
        );
        assert_eq!(browser.playlist_song(|_| 0).unwrap().read().random_index, 3);
        assert_eq!(browser.playlist_song(|_| 2).unwrap().read().random_index, 2);
    }

    #[test]
    fn autoplay_draws_only_from_visible_playable_songs() {
        use crate::library::types::LoadStatus;
        let mut browser = new_browser(0);
        for index in 0..4 {
            let mut chart = empty_chart(index);
            if index == 0 {
                chart.status = LoadStatus::ParserError;
            }
            Arc::make_mut(&mut browser.rows).push(Live {
                id: 0,
                song: crate::library::Song::new(chart),
            });
        }
        browser.visible = vec![0, 3, 1];
        for (draw, expected) in [(0, 3), (1, 1)] {
            let song = browser
                .playlist_song(|range| {
                    assert_eq!(range, 0..2);
                    draw
                })
                .unwrap();
            assert_eq!(song.read().random_index, expected);
        }
        browser.visible = vec![0];
        assert!(
            browser
                .playlist_song(|_| panic!("nothing playable"))
                .is_none()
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
