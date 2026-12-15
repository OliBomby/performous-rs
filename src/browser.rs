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
mod preview;
mod prompts;
mod view;
#[cfg(any(test, all(windows, target_env = "gnu")))]
mod wide_path;
use crate::{animation::Animation, library::Loader};
use cycle::Cycle;
use ffi::{Chart, Key, Order};
pub use layout::{covers, icons, jukebox_cover, jukebox_title, pulse, queued_cover};
pub use preview::{Artwork, artwork, background, cover_art, poll_library};
pub use prompts::{Screen, screen};
use std::cmp::Reverse;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "browser")]
pub mod ffi {
    #[repr(u16)]
    #[derive(Copy, Clone, PartialEq, Eq, Debug)]
    enum Order {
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
    struct Collection {
        view: Box<Browser>,
        loader: Box<Loader>,
    }

    // Always own this as a Rust Box. Field drop order joins the scanner
    // before saving the index and keeps the artwork worker alive until
    // every view and image ticket has been released.
    struct Library {
        loader: Box<Loader>,
        view: Box<Browser>,
        history: Box<History>,
        backgrounds: Box<Backgrounds>,
        artwork: Box<DisplayLoader>,
    }

    struct WebOrder {
        valid: bool,
        order: Order,
        descending: bool,
    }
    struct Key<'a> {
        index: usize,
        selected: bool,
        number: i64,
        text: &'a [u8],
    }
    #[derive(Copy, Clone, Default, Debug)]
    struct Cover {
        index: usize,
        x: f32,
        y: f32,
        z: f32,
        angle: f32,
        brightness: f32,
    }
    #[derive(Default)]
    struct Carousel {
        current: usize,
        total: usize,
        height: f32,
        seconds: f64,
        controllers: bool,
        quarter: f64,
    }
    #[derive(Default)]
    struct Covers {
        entries: [Cover; 8],
        count: usize,
        queue_brightness: f32,
    }
    #[derive(Copy, Clone, Default, Debug)]
    struct Icon {
        sprite: u8,
        x: f32,
    }
    #[derive(Default)]
    struct Icons {
        entries: [Icon; 8],
        count: usize,
    }
    #[derive(Default, Debug)]
    struct Labels {
        no_search: String,
        no_filter: String,
        no_songs: String,
        website: String,
        search: String,
        songs: String,
        options: String,
        sort: String,
        filter: String,
        scores: String,
        jukebox: String,
        start: String,
        open: String,
        kinds: [String; 7],
        orders: [String; 11],
        playlist: [String; 5],
    }
    extern "C++" {
        include!("performous-core/src/devices.rs.h");
        #[namespace = "devices"]
        type Session = crate::devices::Session;
        include!("performous-core/src/graph.rs.h");
        #[namespace = "notegraph"]
        type Painter = crate::graph::ffi::Painter;
        #[namespace = ""]
        type Window = crate::graph::ffi::Window;
        #[namespace = ""]
        type Texture = crate::graph::ffi::Texture;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        #[namespace = "settings"]
        type Item = crate::settings::ffi::Item;
        include!("performous-core/src/playlist.rs.h");
        #[namespace = "playlist"]
        type Queue = crate::playlist::Queue;
        #[namespace = "playlist"]
        type NowPlaying = crate::playlist::NowPlaying;
        include!("performous-core/src/textures.rs.h");
        #[namespace = "textures"]
        type Vertex = crate::textures::ffi::Vertex;
        #[namespace = "textures"]
        type Layout = crate::textures::ffi::Layout;
        include!("performous-core/src/playback.rs.h");
        #[namespace = "playback"]
        type Output = crate::playback::Output;
        include!("performous-core/src/display.rs.h");
        #[namespace = "display"]
        type Matrix = crate::display::ffi::Matrix;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Music = crate::library::ffi::Music;
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
        #[namespace = "library"]
        type Live = crate::library::ffi::Live;
        #[namespace = "library"]
        type Store = crate::library::Store;
        #[namespace = "library"]
        type Progress = crate::library::Progress;
        #[namespace = "catalog"]
        type SongIndex = crate::catalog::SongIndex;
        include!("performous-core/src/scores.rs.h");
        #[namespace = "highscores"]
        type Book = crate::scores::Book;
        #[namespace = "highscores"]
        #[cxx_name = "Store"]
        type History = crate::scores::Store;
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
        include!("performous-core/src/assets.rs.h");
        #[namespace = "assets"]
        type Backgrounds = crate::assets::Backgrounds;
        #[namespace = "textures"]
        type DisplayLoader = crate::textures::DisplayLoader;
        #[namespace = "catalog"]
        type Text = crate::catalog::ffi::Text;
        #[namespace = "profiles"]
        type Resources = crate::profiles::ffi::Resources;
        include!("performous-core/src/game.rs.h");
        #[namespace = "desktop"]
        type ScreenInput<'a> = crate::game::ffi::ScreenInput<'a>;
        include!("performous-core/src/input.rs.h");
        #[namespace = "input"]
        type NavButton = crate::input::ffi::NavButton;
        #[namespace = "input"]
        type NavMenu = crate::input::ffi::NavMenu;
    }
    // SAFETY: calls are synchronous under the browser lock. Native code
    // borrows each row for the call. Returned metadata and path bytes are
    // owned by that row's live song and remain immutable during sorting.
    unsafe extern "C++" {
        include!("songview.hh");
        // Resetting the search returns the live view under the same lock.
        // Clone the chosen chart before the next host callback.
        #[namespace = "playlist"]
        type ScreenHost = crate::playlist::ffi::ScreenHost;
        fn reset_filter(self: Pin<&mut ScreenHost>) -> Result<&Browser>;
        type SongAccess;
        fn settings(self: &SongAccess) -> &Registry;
        fn reload(self: Pin<&mut SongAccess>) -> Result<()>;
        fn library_store(self: &SongAccess) -> &Store;
        #[namespace = "encoding"]
        type Search = crate::encoding::ffi::Search;
        fn matcher(self: Pin<&mut SongAccess>) -> Pin<&mut Search>;
        fn set_strength(self: &SongAccess, case_sensitive: bool) -> Result<()>;
        fn score_book(self: &SongAccess) -> &Book;
        #[cfg(all(windows, not(target_env = "gnu")))]
        fn sort_paths(self: &SongAccess, rows: &[Live], keys: &mut [Key<'_>]) -> Result<()>;
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Shortcut {
        Ignore,
        Backspace,
        Reload,
        Sort,
        Vocals,
        Band,
        FullBand,
        Dance,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Preview {
        Keep,
        Advance,
        Restart,
    }
    struct PreviewChange {
        replace: bool,
        notes: bool,
        song: SharedPtr<Chart>,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum CoverArt {
        Cover,
        Background,
        Dance,
        Band,
        Instrument,
        Singing,
    }
    struct Background {
        zoom: bool,
        scale: f32,
        left: f32,
        right: f32,
    }
    #[derive(Copy, Clone, Debug, Default)]
    struct Context {
        empty: bool,
        filtered: bool,
        playlist_empty: bool,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    enum Action {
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
    struct Command {
        action: Action,
        amount: i32,
    }
    struct PickerFrame<'a> {
        songs: &'a mut Browser,
        access: Pin<&'a mut SongAccess>,
        controls: Pin<&'a mut Controls>,
        audio: &'a Session,
        locale: &'a Text,
        resources: &'a Resources,
    }
    // The browser lock pins these sources for the entire draw. Holding
    // references avoids making a native call for each cover or beat.
    struct Frame<'a> {
        songs: &'a Browser,
        output: &'a Output,
        queue: &'a Queue,
        book: &'a Book,
        locale: &'a Text,
        resources: &'a Resources,
    }
    // SAFETY: Controls runs synchronously under the browser lock. Only
    // update_player borrows the pinned chart mutably, with no row references
    // live. Controls never re-enters the borrowed browser or picker.
    unsafe extern "C++" {
        // The view, ICU search state and game controls are disjoint.
        // No callback takes the browser lock again while the frame is live.
        type PickerHost;
        fn browse(self: Pin<&mut PickerHost>) -> Result<PickerFrame<'_>>;
        type Controls;
        fn queue(self: &Controls) -> &Queue;
        fn notice(self: Pin<&mut Controls>, message: &str) -> Result<()>;
        fn has_stage(self: &Controls) -> Result<bool>;
        fn playing(self: Pin<&mut Controls>) -> &mut NowPlaying;
        fn activate(self: Pin<&mut Controls>, name: &str) -> Result<()>;
        fn save_config(self: Pin<&mut Controls>, system: bool) -> Result<()>;
        fn logo(self: Pin<&mut Controls>, show: bool) -> Result<()>;
        fn preview_chart<'a>(
            self: Pin<&'a mut Controls>,
            song: &'a mut SharedPtr<Chart>,
        ) -> Result<&'a mut Chart>;
        fn load_notes(self: Pin<&mut Controls>, song: &SharedPtr<Chart>) -> Result<()>;
        fn settings(self: &Controls) -> &Registry;
        fn painter(self: &Controls) -> Result<&Painter>;
    }

    extern "Rust" {
        type BrowserArt;
        fn browser_art() -> Box<BrowserArt>;
        fn replace_preview(self: &mut BrowserArt, song: SharedPtr<Chart>);
        fn close(self: &mut BrowserArt, picker: &mut Screen);
        type Screen;
        fn screen() -> Box<Screen>;
        fn enter(self: &mut Screen, labels: Labels);
        fn select_preview(self: &mut Screen, action: Preview, files: &Music) -> bool;
        fn playing(self: &Screen) -> &Music;
        fn stop_preview(self: &mut Screen);
        fn collect_beats(self: &Screen, chart: &mut Chart);
        fn play_preview(
            self: &mut Screen,
            chart: &mut Chart,
            output: &Output,
            suppress: bool,
        ) -> Result<()>;

        fn open_library(
            settings: &Registry,
            text: &Text,
            profiles: &Resources,
            codecs: &Codecs,
            directory: &[u8],
        ) -> Result<Box<Library>>;

        type Loader;
        fn reload_configured(self: &Loader, settings: &Registry) -> Result<()>;
        fn progress(self: &Loader) -> &Progress;
        fn collection(
            settings: &Registry,
            index: &SongIndex,
            directory: &[u8],
        ) -> Result<Collection>;
        type Browser;
        fn new_browser(order: u16) -> Box<Browser>;
        fn search(self: &mut Browser, access: Pin<&mut SongAccess>, query: &str) -> Result<()>;
        fn order(self: &Browser) -> Order;
        fn kind(self: &Browser) -> u16;
        fn filter_kind(
            self: &mut Browser,
            access: Pin<&mut SongAccess>,
            direction: i32,
        ) -> Result<()>;
        fn dispatch(
            self: &mut Browser,
            picker: &mut Screen,
            access: Pin<&mut SongAccess>,
            host: Pin<&mut Controls>,
            output: &Output,
            button: NavButton,
            axis: NavMenu,
        ) -> Result<()>;
        fn update_player(
            self: &mut Browser,
            picker: &mut Screen,
            access: Pin<&mut SongAccess>,
            host: Pin<&mut Controls>,
            output: &Output,
            art: &mut BrowserArt,
        ) -> Result<()>;
        fn control(
            self: &mut Browser,
            picker: &mut Screen,
            access: Pin<&mut SongAccess>,
            button: NavButton,
            axis: NavMenu,
            playlist_empty: bool,
        ) -> Result<Command>;
        fn key_input(
            self: &mut Browser,
            picker: &mut Screen,
            access: Pin<&mut SongAccess>,
            event: &ScreenInput,
        ) -> Result<bool>;
        fn sort_specific(
            self: &mut Browser,
            access: Pin<&mut SongAccess>,
            order: u16,
            descending: bool,
        ) -> Result<()>;
        fn update(self: &mut Browser, access: Pin<&mut SongAccess>) -> Result<()>;
        fn preview(
            self: &mut Browser,
            picker: &mut Screen,
            access: Pin<&mut SongAccess>,
            output: &Output,
        ) -> Result<PreviewChange>;
        fn refresh(self: &mut Browser, access: Pin<&mut SongAccess>) -> Result<()>;
        fn sort_view(self: &mut Browser, access: &SongAccess, descending: bool) -> Result<()>;
        fn rows(self: &Browser) -> &[Live];
        fn selected(self: &Browser) -> SharedPtr<Chart>;
        fn visible(self: &Browser) -> &[usize];
        fn target(self: &Browser) -> usize;
        fn navigate(self: &mut Browser, amount: i32, relative: bool);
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
    rows: Vec<ffi::Live>,
    visible: Vec<usize>,
    target: usize,
}

fn open_library(
    settings: &ffi::Registry,
    text: &ffi::Text,
    profiles: &ffi::Resources,
    codecs: &ffi::Codecs,
    directory: &[u8],
) -> Result<Box<ffi::Library>, Box<dyn std::error::Error>> {
    let artwork = crate::textures::display_loader()?;
    let backgrounds = crate::assets::installation()?.backgrounds()?;
    let history = crate::scores::open_history(text, profiles, codecs)?;
    let ffi::Collection { loader, view } = collection(settings, history.index(), directory)?;
    Ok(Box::new(ffi::Library {
        loader,
        view,
        history,
        backgrounds,
        artwork,
    }))
}

fn collection(
    settings: &ffi::Registry,
    index: &ffi::SongIndex,
    directory: &[u8],
) -> Result<ffi::Collection, Box<dyn std::error::Error>> {
    let order = settings.read("songs/sort-order", crate::settings::ffi::Item::count)?;
    let view = new_browser(order);
    let loader = crate::library::loader(index, directory);
    loader.reload_configured(settings)?;
    Ok(ffi::Collection { view, loader })
}

pub fn new_browser(order: u16) -> Box<Browser> {
    Box::new(Browser {
        refresh: Animation::timer(),
        first: true,
        filter: String::new(),
        order: Cycle::selector(order, ORDERS.len()),
        kind: Cycle::selector(0, CATEGORIES.len()),
        rows: Vec::new(),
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

pub fn web_order(query: &str) -> ffi::WebOrder {
    let invalid = ffi::WebOrder {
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
    ffi::WebOrder {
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
