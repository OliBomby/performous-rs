//! Song list navigation, filtering and ordering. The browser owns a snapshot of
//! the live songs. The host supplies ICU matching.
mod art;
pub use art::{BrowserArt, CoverCache, browser_art};
mod controls;
mod cycle;
mod input;
mod layout;
mod paint;
mod picker;
pub(crate) use picker::Picker;
mod presentation;
mod preview;
mod prompts;
mod view;
use crate::{animation::Animation, library::Loader};
use cycle::Cycle;
pub use layout::{covers, icons, jukebox_cover, jukebox_title, pulse, queued_cover};
pub use preview::{Artwork, artwork, background, cover_art, poll_library};
pub use prompts::{Screen, screen};
use std::cmp::Reverse;
use std::sync::Arc;
use types::{Chart, Key, Order};

pub mod types {
    #[repr(u16)]
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Order {
        Random,
        Title,
        Artist,
        Edition,
        Genre,
        Path,
        Language,
        Score,
        MostSung,
        FileTime,
        Creator,
    }

    pub struct WebOrder {
        pub valid: bool,
        pub order: Order,
        pub descending: bool,
    }

    pub struct Key<'a> {
        pub index: usize,
        pub selected: bool,
        pub number: i64,
        pub text: &'a [u8],
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Shortcut {
        Ignore,
        Backspace,
        Search,
        Reload,
        Sort,
        Vocals,
        Band,
        FullBand,
        Dance,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Preview {
        Keep,
        Advance,
        Restart,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Action {
        Idle,
        Pause,
        PlayQueue,
        Shuffle,
        ViewQueue,
        ClearQueue,
        Back,
        Select,
        Advance,
        Sort,
        Filter,
        Seek,
        Play,
        Queue,
        ClearSearch,
        Intro,
    }
    #[derive(Debug)]
    pub struct Command {
        pub action: Action,
        pub amount: i32,
    }

    pub use super::presentation::*;
    pub use crate::input::types::{NavButton, NavMenu};

    pub use crate::library::types::{Chart, ChartText, Music};

    pub use crate::{
        catalog::{SongIndex, types::Text},
        game::types::ScreenInput,
        library::{Live, Song, Store},
        playback::Output,
        scores::Book,
        settings::Registry,
    };
    pub struct SongAccess<'a> {
        pub store: &'a Store,
        pub book: &'a Book,
        pub charts: &'a ChartText,
    }
    pub(crate) use crate::menu::types::PanelHost;
    pub use crate::{
        display::types::Matrix,
        graph::types::{DrawState, Painter},
        textures::types::Layout,
    };
}

pub(crate) struct CatalogView<'a> {
    pub songs: &'a mut Browser,
    pub loader: &'a Loader,
    history: &'a crate::scores::Store,
    charts: &'a types::ChartText,
}

pub(crate) struct PickerFrame<'a> {
    pub list: CatalogView<'a>,
    pub queue: &'a crate::playlist::Queue,
    pub performance: &'a crate::menu::Performance,
}

impl types::PanelHost<'_> {
    pub(crate) fn browse(&mut self) -> PickerFrame<'_> {
        PickerFrame {
            list: CatalogView {
                songs: self.songs,
                loader: self.loader,
                history: self.store,
                charts: self.locale,
            },
            queue: self.queue,
            performance: self.performance,
        }
    }
}

const CATEGORIES: [u16; 7] = [0, 1, 2, 2, 3, 3, 4];
const ORDERS: [Order; 11] = [
    Order::Random,
    Order::Title,
    Order::Artist,
    Order::Edition,
    Order::Genre,
    Order::Path,
    Order::Language,
    Order::Score,
    Order::MostSung,
    Order::FileTime,
    Order::Creator,
];

pub struct Browser {
    refresh: Animation,
    first: bool,
    filter: String,
    order: Cycle<u16>,
    kind: Cycle<u16>,
    rows: Arc<Vec<types::Live>>,
    visible: Vec<usize>,
    target: usize,
}

impl<'a> CatalogView<'a> {
    // The returned references borrow only shared resources. The view
    // remains independently mutable while filtering or updating a preview.
    pub(crate) fn access(&self) -> types::SongAccess<'a> {
        types::SongAccess {
            store: self.loader.progress().songs(),
            book: self.history.history(),
            charts: self.charts,
        }
    }

    pub(crate) fn search(&mut self, query: &str) -> Result<(), String> {
        self.songs.search(&self.access(), query)
    }
}

impl types::SongAccess<'_> {
    fn text(&self) -> &types::Text {
        self.charts.locale()
    }
}

// Stop the scanner before saving the scorebook. Release image tickets
// before joining the display worker, with the GL context still alive.
pub(crate) struct Library {
    pub loader: Loader,
    pub catalog: Arc<std::sync::Mutex<Catalog>>,
    pub backgrounds: crate::assets::Backgrounds,
    _artwork: Box<crate::textures::DisplayLoader>,
}

// Only the browser and scores are shared with other list readers. They
// never receive the image loader, backgrounds or a reference to a screen.
pub(crate) struct Catalog {
    pub view: Box<Browser>,
    pub history: Box<crate::scores::Store>,
    #[cfg(feature = "webserver")]
    pub notice: String,
}

pub(crate) fn open_library(
    text: &types::Text,
    directory: &[u8],
) -> Result<Box<Library>, Box<dyn std::error::Error>> {
    let artwork = crate::textures::display_loader()?;
    let backgrounds = crate::assets::installation()?.backgrounds()?;
    let history = crate::scores::open_history(text)?;
    let Collection { view, loader } = collection(text.settings(), history.index(), directory)?;
    Ok(Box::new(Library {
        loader,
        catalog: Arc::new(std::sync::Mutex::new(Catalog {
            view,
            history,
            #[cfg(feature = "webserver")]
            notice: "Trying to connect to webserver".into(),
        })),
        backgrounds,
        _artwork: artwork,
    }))
}

struct Collection {
    view: Box<Browser>,
    loader: Loader,
}

fn collection(
    settings: &types::Registry,
    index: &types::SongIndex,
    directory: &[u8],
) -> Result<Collection, Box<dyn std::error::Error>> {
    let order = settings.read("songs/sort-order", crate::settings::types::Item::count)?;
    let view = new_browser(order);
    let loader = crate::library::loader(index, directory);
    loader.reload_configured(settings)?;
    Ok(Collection { view, loader })
}

pub fn new_browser(order: u16) -> Box<Browser> {
    Box::new(Browser {
        refresh: Animation::timer(),
        first: true,
        filter: String::new(),
        order: Cycle::selector(order, ORDERS.len()),
        kind: Cycle::selector(0, CATEGORIES.len()),
        rows: Arc::default(),
        visible: Vec::new(),
        target: 0,
    })
}

impl Browser {
    pub fn refresh_due(&self, changed: bool) -> bool {
        changed && self.refresh.get() > 0.5
    }

    pub fn begin_filter(&self) {
        // Reset the value only. The original timer measures from its last read.
        self.refresh.value.set(0.0);
    }

    pub fn first_update(&mut self) -> bool {
        std::mem::take(&mut self.first)
    }

    pub fn set_filter(&mut self, filter: &str) -> bool {
        if self.filter == filter {
            return false;
        }
        filter.clone_into(&mut self.filter);
        true
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn order(&self) -> Order {
        ORDERS[usize::from(self.order.get())]
    }

    pub fn set_order(&mut self, order: u16) {
        self.order.select(order);
    }

    pub fn change_order(&mut self, direction: i32) {
        self.order.navigate(direction);
    }

    pub fn kind(&self) -> u16 {
        self.kind.get()
    }

    pub fn change_kind(&mut self, direction: i32) {
        self.kind.navigate(direction);
    }

    pub fn cycle(&mut self, category: u16) {
        let start = if CATEGORIES[usize::from(self.kind())] == category {
            usize::from(self.kind()) + 1
        } else {
            0
        };
        let index = (start..CATEGORIES.len())
            .find(|&i| CATEGORIES[i] == category)
            .unwrap_or(0) as u16;
        self.kind.select(index);
    }

    pub fn accepts(&self, chart: &Chart) -> bool {
        let rhythm = || chart.band.has("Drums") || chart.band.has("Keyboard");
        let vocals = chart.vocals.tracks.len();
        match self.kind() {
            1 => !chart.dance.tracks.is_empty(),
            2 => vocals > 0,
            3 => vocals > 1,
            4 => chart.band.has_guitars(),
            5 => rhythm(),
            6 => vocals > 0 && chart.band.has_guitars() && rhythm(),
            _ => true,
        }
    }

    pub fn arrange(&mut self, keys: &mut [Key<'_>], descending: bool) {
        // The text comparators use std::string byte order. ICU is used for
        // search and XML export.
        match self.order() {
            Order::Title | Order::Artist | Order::Creator => {
                // Artist and title lists have long runs of equal prefixes.
                // Group those using compact keys first, then compare full
                // strings only within runs. Both passes preserve tie order.
                let mut short = self.order() == Order::Creator;
                let mut ranks: Vec<_> = keys
                    .iter()
                    .enumerate()
                    .map(|(i, key)| {
                        short = short && key.text.len() <= 8 && key.text.last() != Some(&0);
                        let bytes = match key.text.first_chunk::<8>() {
                            Some(prefix) => *prefix,
                            None => {
                                let mut bytes = [0; 8];
                                bytes[..key.text.len()].copy_from_slice(key.text);
                                bytes
                            }
                        };
                        (u64::from_be_bytes(bytes), i)
                    })
                    .collect();
                ranks.sort_by_key(|&(prefix, _)| prefix);
                if !short {
                    // Zero padding can also tie distinct short binary keys.
                    for run in ranks.chunk_by_mut(|a, b| a.0 == b.0) {
                        if run.len() > 1 {
                            run.sort_by_key(|&(_, i)| keys[i].text);
                        }
                    }
                }
                self.store(ranks.iter().map(|&(_, i)| &keys[i]), descending);
                return;
            }
            #[cfg(unix)]
            Order::Path => {
                // Pack the component keys once so comparisons never rescan
                // path separators or cross into the native filesystem API.
                let mut paths = Vec::with_capacity(keys.iter().map(|k| k.text.len() + 1).sum());
                let mut ranks = Vec::with_capacity(keys.len());
                for (i, key) in keys.iter().enumerate() {
                    let start = paths.len();
                    path_key(key.text, &mut paths);
                    ranks.push((start..paths.len(), i));
                }
                ranks.sort_by_key(|(range, _)| &paths[range.clone()]);
                self.store(ranks.iter().map(|&(_, i)| &keys[i]), descending);
                return;
            }
            // Windows keys have already been ordered by their wide components.
            #[cfg(not(unix))]
            Order::Path => (),
            Order::Random => keys.sort_by_key(|key| key.number),
            Order::Score | Order::MostSung | Order::FileTime => {
                keys.sort_by_key(|key| Reverse(key.number))
            }
            _ => keys.sort_by_key(|key| key.text),
        }
        self.store(keys.iter(), descending);
    }

    fn store<'a, 'b: 'a>(
        &mut self,
        rows: impl DoubleEndedIterator<Item = &'a Key<'b>>,
        descending: bool,
    ) {
        self.visible.clear();
        let mut target = None;
        let mut append = |key: &Key<'_>| {
            if key.selected {
                target.get_or_insert(self.visible.len());
            }
            self.visible.push(key.index);
        };
        // Descending reverses even equal-key runs in the original browser.
        if descending {
            rows.rev().for_each(&mut append);
        } else {
            rows.for_each(append);
        }
        self.target = target.unwrap_or_default();
    }

    pub fn visible(&self) -> &[usize] {
        &self.visible
    }
    pub fn target(&self) -> usize {
        self.target
    }

    pub fn navigate(&mut self, amount: i32, relative: bool) {
        if !self.visible.is_empty() {
            let from = if relative { self.target as i64 } else { 0 };
            self.target = (from + i64::from(amount)).rem_euclid(self.visible.len() as i64) as usize;
        }
    }
}

/// POSIX filesystem paths compare by root, then lexicographically by
/// component, with an empty final component for a trailing separator.
/// NUL sorts below every filename byte and cannot occur in a POSIX path.
#[cfg(unix)]
fn path_key(text: &[u8], output: &mut Vec<u8>) {
    output.push(u8::from(text.first() == Some(&b'/')));
    let mut separator = true;
    for &byte in text {
        if byte == b'/' {
            if !separator {
                output.push(0);
            }
            separator = true;
        } else {
            output.push(byte);
            separator = false;
        }
    }
}

pub fn web_order(query: &str) -> types::WebOrder {
    let invalid = types::WebOrder {
        valid: false,
        order: Order::Random,
        descending: false,
    };
    let Some((field, direction)) = query.split_once("&order=") else {
        return invalid;
    };
    let order = match field {
        "sort=artist" => Order::Artist,
        "sort=title" => Order::Title,
        "sort=language" => Order::Language,
        "sort=edition" => Order::Edition,
        "sort=creator" => Order::Creator,
        _ => return invalid,
    };
    types::WebOrder {
        valid: matches!(direction, "ascending" | "descending"),
        order,
        descending: direction == "descending",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;

    #[test]
    fn refresh_clock_advances_only_when_changes_are_pending() {
        WALL.set(0);
        let mut browser = new_browser(0);
        assert!(browser.first_update());
        assert!(!browser.first_update());
        WALL.set(500_000_000);
        assert!(!browser.refresh_due(true));
        WALL.set(500_000_001);
        assert!(browser.refresh_due(true));
        browser.begin_filter();
        WALL.set(900_000_000);
        assert!(!browser.refresh_due(false));
        browser.begin_filter();
        WALL.set(1_100_000_000);
        assert!(browser.refresh_due(true));
    }
}
