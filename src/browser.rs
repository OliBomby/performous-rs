//! Song list navigation, filtering and ordering. The browser owns a snapshot of
//! the live songs. The host supplies ICU matching.
mod art;
pub(crate) use art::{BrowserArt, CoverCache};
mod controls;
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
pub use layout::{covers, icons, jukebox_title, pulse};
pub(crate) use layout::{jukebox_cover, queued_cover};
pub use preview::{Artwork, artwork, background, cover_art};
pub use prompts::{Screen, screen};
use std::cmp::Reverse;
use std::sync::Arc;
use types::{Chart, Key, Order};
#[cfg(feature = "webserver")]
pub(crate) use view::WebView;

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
        GenerateOffVocal,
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

    pub(crate) use crate::library::types::Chart;

    pub(crate) use crate::{
        catalog::{SongIndex, types::Text},
        game::types::ScreenInput,
        library::{Live, Store},
        playback::Output,
        scores::Book,
    };
    pub(crate) struct SongAccess<'a> {
        pub store: &'a Store,
        pub book: &'a Book,
    }
    pub(crate) use crate::menu::types::PanelHost;
    pub(crate) use crate::{
        display::types::Matrix,
        graph::types::{DrawState, Painter},
        textures::types::Layout,
    };
}

pub(crate) struct CatalogView<'a> {
    pub songs: &'a mut Browser,
    pub loader: &'a Loader,
    history: &'a crate::scores::Store,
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
                songs: &mut self.library.view,
                loader: &self.library.loader,
                history: self.library.history.get(),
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
    order: Order,
    kind: u16,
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
        }
    }

    pub(crate) fn search(&mut self, query: &str) -> Result<(), String> {
        self.songs.search(&self.access(), query)
    }
}

// Stop the scanner before saving the scorebook. Release image tickets
// before joining the display worker, with the GL context still alive.
pub(crate) struct Library {
    pub loader: Loader,
    pub view: Box<Browser>,
    pub history: History,
    #[cfg(feature = "webserver")]
    pub notice: Arc<std::sync::Mutex<crate::http::Notice>>,
    pub backgrounds: crate::assets::Backgrounds,
    _artwork: Box<crate::textures::DisplayLoader>,
}

pub(crate) fn open_library(directory: &[u8]) -> Result<Box<Library>, Box<dyn std::error::Error>> {
    let artwork = crate::textures::display_loader()?;
    let backgrounds = crate::assets::installation()?.backgrounds()?;
    let settings = crate::settings::desktop_settings();
    let order = settings.read("songs/sort-order", crate::settings::types::Item::count)?;
    let view = new_browser(order);
    let mut loader = crate::library::loader(&types::SongIndex::default(), directory);
    let (send, pending) = std::sync::mpsc::channel();
    loader.start_configured(settings, move |index| {
        let _ = send.send(crate::scores::open_history(index));
    })?;
    let history = History {
        pending,
        ready: Default::default(),
    };
    Ok(Box::new(Library {
        loader,
        view,
        history,
        #[cfg(feature = "webserver")]
        notice: Arc::default(),
        backgrounds,
        _artwork: artwork,
    }))
}

// The intro never needs the database. Only a score consumer waits for
// it, and every published song already has its original ID. If the user
// quits from the intro, dropping the receiver still saves the queued Store
// after the loader has joined.
pub(crate) struct History {
    pending: std::sync::mpsc::Receiver<crate::scores::Store>,
    ready: std::cell::OnceCell<crate::scores::Store>,
}

impl History {
    pub(crate) fn get(&self) -> &crate::scores::Store {
        self.ready
            .get_or_init(|| self.pending.recv().expect("song loader returned the scorebook"))
    }

    pub(crate) fn get_mut(&mut self) -> &mut crate::scores::Store {
        self.get();
        self.ready.get_mut().expect("scorebook initialized")
    }
}

pub fn new_browser(order: u16) -> Box<Browser> {
    Box::new(Browser {
        refresh: Animation::timer(),
        first: true,
        filter: String::new(),
        order: ORDERS.get(usize::from(order)).copied().unwrap_or(Order::Random),
        kind: 0,
        rows: Arc::default(),
        visible: Vec::new(),
        target: 0,
    })
}

// Zero resets the selector. Other steps wrap, including negative page jumps.
fn cycle_index(current: u16, steps: i32, count: usize) -> usize {
    if steps == 0 {
        return 0;
    }
    (i64::from(current) + i64::from(steps)).rem_euclid(count as i64) as usize
}

impl Browser {
    pub(crate) fn refresh_due(&self, changed: bool) -> bool {
        changed && self.refresh.get() > 0.5
    }

    pub(crate) fn begin_filter(&mut self) {
        self.refresh.restart(0.0);
    }

    pub(crate) fn first_update(&mut self) -> bool {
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
        self.order
    }

    pub fn change_order(&mut self, direction: i32) {
        self.order = ORDERS[cycle_index(self.order as u16, direction, ORDERS.len())];
    }

    pub fn kind(&self) -> u16 {
        self.kind
    }

    pub fn change_kind(&mut self, direction: i32) {
        self.kind = cycle_index(self.kind, direction, CATEGORIES.len()) as u16;
    }

    pub fn cycle(&mut self, category: u16) {
        let current = usize::from(self.kind);
        let start = if CATEGORIES[current] == category {
            current + 1
        } else {
            0
        };
        self.kind = (start..CATEGORIES.len())
            .find(|&i| CATEGORIES[i] == category)
            .unwrap_or(0) as u16;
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
        match self.order() {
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
            Order::Score | Order::MostSung | Order::FileTime => keys.sort_by_key(|key| Reverse(key.number)),
            _ => {
                let mut sort = crate::collation::SortKeys::new();
                keys.sort_by_cached_key(|key| {
                    let mut bytes = Vec::new();
                    sort.append(&mut bytes, key.text);
                    // ICU ignores NULs. Retain their order in binary keys.
                    if key.text.contains(&0) {
                        bytes.extend_from_slice(key.text);
                    }
                    bytes
                });
            }
        }
        self.store(keys.iter(), descending);
    }

    fn store<'a, 'b: 'a>(&mut self, rows: impl DoubleEndedIterator<Item = &'a Key<'b>>, descending: bool) {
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
    fn every_sort_order_round_trips_through_its_saved_index() {
        for order in ORDERS {
            assert_eq!(new_browser(order as u16).order(), order);
        }
    }

    #[test]
    fn invalid_saved_order_and_zero_steps_reset_the_selectors() {
        let mut browser = new_browser(u16::MAX);
        assert_eq!(browser.order(), Order::Random);
        browser.change_order(-1);
        browser.change_kind(-1);
        assert_eq!(browser.order(), Order::Creator);
        assert_eq!(browser.kind(), 6);
        browser.change_order(0);
        browser.change_kind(0);
        assert_eq!(browser.order(), Order::Random);
        assert_eq!(browser.kind(), 0);
    }

    #[test]
    fn order_and_filter_wrap_even_for_extreme_steps() {
        let mut browser = new_browser(Order::Artist as u16);
        browser.change_kind(2);
        for steps in [i32::MAX, i32::MIN] {
            browser.change_order(steps);
            browser.change_kind(steps);
        }
        assert_eq!(browser.order(), Order::Title);
        assert_eq!(browser.kind(), 1);
    }

    #[test]
    fn refresh_waits_half_a_second_from_the_latest_filter_change() {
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
        assert!(!browser.refresh_due(true));
        WALL.set(1_400_000_001);
        assert!(browser.refresh_due(true));
    }
}
