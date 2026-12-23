//! Text entry survives leaving the song screen. The library's active filter
//! can change independently when the playlist uses it.
use super::{preview::Timers, types::Labels};

#[derive(Default)]
pub struct Screen {
    pub(super) sprites: Vec<crate::textures::types::Vertex>,
    pub(super) cue: super::preview::Cue,
    pub(super) playing: crate::library::types::Music,
    pub(super) timers: Timers,
    pub(super) popup: Option<crate::menu::types::State>,
    pub menu: u32,
    pub info: i32,
    pub jukebox: bool,
    pub(super) search: String,
    labels: Labels,
    title: String,
    scores: String,
    sort: [String; 11],
    filter: [String; 7],
}

pub fn screen() -> Box<Screen> {
    Box::new(Screen::new())
}

impl Screen {
    pub(super) fn new() -> Self {
        Self {
            menu: 1,
            ..Default::default()
        }
    }

    pub(crate) fn open(
        &mut self,
        audio: &crate::devices::Session,
        painter: &super::types::Painter,
        art: &mut super::BrowserArt,
    ) -> super::art::Result<()> {
        audio.fade_music(painter.settings())?;
        let tr = |key| painter.translate(key);
        self.enter(Labels {
            no_search: tr("Sorry, no songs match the search!")?,
            no_filter: tr("Sorry, no songs match the filter!")?,
            no_songs: tr("No songs found!")?,
            website: tr("Visit performous.org for free songs")?,
            search: tr("<type in to search>")?,
            songs: tr("songs")?,
            options: tr("options")?,
            sort: tr("sort order: ")?,
            filter: tr("type filter: ")?,
            scores: tr("hiscores")?,
            jukebox: tr("jukebox mode")?,
            start: tr("start a playlist with this song!")?,
            open: tr("open the playlist menu")?,
            kinds: [
                tr("show all songs")?,
                tr("has dance")?,
                tr("has vocals")?,
                tr("has duet")?,
                tr("has guitar")?,
                tr("drums or keytar")?,
                tr("full band")?,
            ],
            orders: [
                tr("random order")?,
                tr("sorted by song")?,
                tr("sorted by artist")?,
                tr("sorted by edition")?,
                tr("sorted by genre")?,
                tr("sorted by path")?,
                tr("sorted by language")?,
                tr("sorted by score")?,
                tr("sort by most sung")?,
                tr("sort by file time")?,
                tr("sorted by creator")?,
            ],
            playlist: [
                tr("Play")?,
                tr("Shuffle")?,
                tr("View playlist")?,
                tr("Clear playlist")?,
                tr("Back")?,
            ],
        });
        art.reload(painter)
    }

    pub fn enter(&mut self, mut labels: Labels) {
        self.timers.idle.restart(0.);
        self.close_menu();
        self.info = 0;
        self.leave_jukebox();
        // Keep spacing, including trailing spaces in translated labels.
        self.sort = labels
            .orders
            .each_ref()
            .map(|name| format!("↔ {} {name}", labels.sort));
        self.filter = labels
            .kinds
            .each_ref()
            .map(|name| format!("↔ {} {name}", labels.filter));
        labels.search = format!(
            "{}   ↔ {}    ↕ {}",
            labels.search, labels.songs, labels.options
        );
        labels.scores = format!("↔ {}   ↵ {}", labels.scores, labels.jukebox);
        labels.start.insert_str(0, "↵ ");
        labels.open.insert_str(0, "↵ ");
        self.labels = labels;
    }

    pub fn menu(&self) -> u32 {
        self.menu
    }
    pub fn jukebox(&self) -> bool {
        self.jukebox
    }
    pub fn popup_open(&self) -> bool {
        self.popup.is_some()
    }

    pub fn popup_index(&self) -> usize {
        self.popup.as_ref().map_or(0, |nav| nav.selected as usize)
    }

    pub fn playlist_titles(&self) -> &[String] {
        &self.labels.playlist
    }

    pub fn close_menu(&mut self) {
        self.popup = None;
        self.menu = 1;
    }
    pub(crate) fn leave_jukebox(&mut self) {
        self.jukebox = false;
    }

    pub fn edit(&mut self, text: &[u8]) {
        if let Ok(text) = std::str::from_utf8(text) {
            self.search.push_str(text);
        }
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    /// Jukebox draws only the caption. In normal mode the caller appends
    /// the current scores directly into the retained label buffer.
    pub(super) fn present_song(&mut self, chart: &super::Chart) -> Option<&mut String> {
        let info = &chart.info;
        self.title.clear();
        if self.jukebox {
            self.title.push_str(&info.title);
            self.title.push('\n');
            self.title.push_str(&info.artist);
        } else {
            self.title.push_str(&info.artist);
            self.title.push_str(": ");
            self.title.push_str(&info.title);
        }
        self.scores.clear();
        (!self.jukebox).then_some(&mut self.scores)
    }

    pub(crate) fn present_empty(&mut self, kind: u16) {
        let mut title = std::mem::take(&mut self.title);
        title.clear();
        title.push_str(self.empty_message(kind));
        self.title = title;
        self.scores.clear();
    }

    pub fn caption(&self) -> &[u8] {
        self.title.as_bytes()
    }

    pub(crate) fn score_text(&self) -> &[u8] {
        self.scores.as_bytes()
    }

    pub(crate) fn order_text(
        &self,
        empty: bool,
        kind: u16,
        order: u16,
        playlist_empty: bool,
    ) -> &[u8] {
        self.prompt(empty, kind, order, playlist_empty).as_bytes()
    }

    pub fn empty_message(&self, kind: u16) -> &str {
        if !self.search.is_empty() {
            &self.labels.no_search
        } else if kind != 0 {
            &self.labels.no_filter
        } else {
            &self.labels.no_songs
        }
    }

    pub fn prompt(&self, empty: bool, kind: u16, order: u16, playlist_empty: bool) -> &str {
        let labels = &self.labels;
        let kind = usize::from(kind);
        let order = usize::from(order);
        match if empty { 1 } else { self.menu } {
            0 if playlist_empty => &labels.start,
            0 => &labels.open,
            1 if !self.search.is_empty() => &self.search,
            1 if kind != 0 => labels.kinds.get(kind).map_or("", String::as_str),
            1 if empty => &labels.website,
            1 if order != 0 => labels.orders.get(order).map_or("", String::as_str),
            1 => &labels.search,
            2 => self.sort.get(order).map_or("", String::as_str),
            3 => self.filter.get(kind).map_or("", String::as_str),
            4 => &labels.scores,
            _ => "",
        }
    }
}

#[test]
fn the_browser_and_jukebox_use_different_caption_order_and_clear_scores() {
    let mut screen = screen();
    screen.enter(Labels {
        no_filter: "No tracks".into(),
        ..Default::default()
    });
    let mut chart = crate::library::empty_chart(0);
    chart.info.artist = "Écho".into();
    chart.info.title = "星".into();
    screen.present_song(&chart).unwrap().push_str("1. Ada");
    assert_eq!(screen.caption(), "Écho: 星".as_bytes());
    assert_eq!(screen.score_text(), b"1. Ada");
    screen.present_empty(1);
    assert_eq!(screen.caption(), b"No tracks");
    assert!(screen.score_text().is_empty());
    screen.present_song(&chart).unwrap().push_str("2. Mei");
    screen.jukebox = true;
    assert!(screen.present_song(&chart).is_none());
    assert!(screen.score_text().is_empty());
    assert_eq!(screen.caption(), "星\nÉcho".as_bytes());
}
