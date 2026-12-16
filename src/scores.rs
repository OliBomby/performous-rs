//! Score history and end-of-song results. Stable ties matter both when
//! choosing a winner and when writing old scores back to the XML database.
mod board;
mod book;
mod panel;
mod store;
pub use board::{Board, board};
pub use book::{Book, book};
pub use panel::{ScorePanel, score_panel};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::OnceLock;
pub use store::{Store, open_history, open_store};

#[cfg(feature = "native-tests")]
#[allow(unsafe_code)]
#[cxx::bridge(namespace = "highscores")]
mod native {
    extern "C++" {
        include!("performous-core/src/database.rs.h");
        #[namespace = "saved"]
        #[cxx_name = "Score"]
        type Entry = crate::database::ffi::Score;
        include!("performous-core/src/catalog.rs.h");
        #[namespace = "catalog"]
        type SongIndex = crate::catalog::SongIndex;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Chart = crate::library::ffi::Chart;
        #[namespace = "library"]
        type Song = crate::library::Song;
        #[namespace = "catalog"]
        type Text = crate::catalog::ffi::Text;
        include!("scorehost.hh");
    }
    extern "Rust" {
        #[derive(ExternType)]
        type Book;
        #[derive(ExternType)]
        type Store;
        fn open_store(filename: &[u8], text: &Text) -> Box<Store>;
        fn save(self: &Store);
        fn index(self: &Store) -> &SongIndex;
        fn history(self: &Store) -> &Book;
        fn book(filename: &[u8]) -> Box<Book>;
        fn live_count(self: &Book, song: &Song, level: u16) -> Result<usize>;
        fn live_top(self: &Book, song: &Song, level: u16) -> Result<u32>;
        fn live_panel(
            self: &Book,
            song: &Song,
            text: &Text,
            level: u16,
            format: &str,
        ) -> Result<String>;
    }
}

/// Score queries and results are local to the game.
pub mod ffi {
    pub use crate::vocals::ffi::StarColor;
    pub use crate::{
        catalog::{SongIndex, ffi::Text},
        database::ffi::Score as Entry,
        library::{Song, ffi::Chart},
    };
    #[derive(Copy, Clone, Default)]
    pub struct Filter {
        pub level: u16,
        pub by_player: bool,
        pub player: u32,
        pub by_song: bool,
        pub song: u32,
        pub maximum: u32,
    }
    #[derive(Copy, Clone, PartialEq, Eq, Debug)]
    pub enum Category {
        Singing,
        Dancing,
        Band,
    }
    #[derive(Copy, Clone, PartialEq, Eq, Debug)]
    pub enum Award {
        NoPlayer,
        HitSinger,
        LeadSinger,
        Maniac,
        Hoofer,
        Virtuoso,
        Rocker,
        RisingStar,
        Amateur,
        Loser,
        ToneDeaf,
    }
    pub struct Placement {
        pub score: u32,
        pub category: Category,
        pub track: String,
        pub label: String,
        pub color: StarColor,
        pub text: String,
        pub bar: Bar,
    }
    #[derive(Default)]
    pub struct Bar {
        pub x: f32,
        pub fraction: f32,
    }
    pub struct PanelRow {
        pub index: usize,
        pub first: bool,
        pub last: bool,
    }
}

use ffi::{Award, Bar, Category, Entry, Filter};

const MAX_SCORE: u32 = 10_000;
const TOP: usize = 16;

#[derive(Default)]
pub struct History {
    entries: Vec<Entry>,
    by_song: HashMap<(u32, u16), SongScores>,
}

#[derive(Default)]
struct SongScores {
    // Descending score, then insertion order for ties.
    order: Vec<usize>,
    // The browser draws this grouping every frame. Keep dates, players
    // and localized numbers out of it so those edits are visible at once.
    panel: OnceLock<Box<[ffi::PanelRow]>>,
}

pub fn history() -> Box<History> {
    Box::default()
}

impl History {
    /// Admission must see file order, including ties and earlier top-sixteen scores.
    pub fn restore(&mut self, scores: Vec<Entry>, minimum: u32) -> Result<(), String> {
        for score in scores {
            self.insert(score, minimum)?;
        }
        Ok(())
    }

    pub fn saved_scores(&self) -> Vec<Entry> {
        self.sorted()
            .into_iter()
            .map(|i| self.entries[i].clone())
            .collect()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn sorted(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.entries.len()).collect();
        order.sort_by_key(|&i| Reverse(self.entries[i].score));
        order
    }

    pub fn for_song(&self, song: u32, level: u16) -> &[usize] {
        self.by_song
            .get(&(song, level))
            .map_or(&[], |scores| &scores.order)
    }

    pub fn panel(&self, song: u32, level: u16) -> &[ffi::PanelRow] {
        let Some(scores) = self.by_song.get(&(song, level)) else {
            return &[];
        };
        scores.panel.get_or_init(|| {
            // The input is already in score order. A stable sort by track keeps
            // equal scores in insertion order, including across saved games.
            let mut order = scores.order.clone();
            let track = |i: usize| self.entries[i].track.as_str();
            order.sort_by_key(|&i| track(i));
            let mut rows = Vec::with_capacity(order.len());
            for group in order.chunk_by(|&a, &b| track(a) == track(b)).take(8) {
                rows.extend(group.iter().enumerate().map(|(i, &index)| ffi::PanelRow {
                    index,
                    first: i == 0,
                    last: i + 1 == group.len(),
                }));
            }
            rows.into_boxed_slice()
        })
    }

    pub fn top(&self, song: u32, level: u16) -> u32 {
        self.for_song(song, level)
            .first()
            .map_or(0, |&i| self.entries[i].score)
    }

    pub fn qualifies(
        &self,
        score: u32,
        song: u32,
        level: u16,
        track: &str,
        minimum: u32,
    ) -> Result<bool, String> {
        if score > MAX_SCORE {
            return Err(format!(
                "Invalid score value, maximum is {MAX_SCORE} but got {score}"
            ));
        }
        if score < minimum {
            return Ok(false);
        }
        let mut position = 0;
        for &i in self.for_song(song, level) {
            let item = &self.entries[i];
            if score > item.score {
                break;
            }
            if item.track == track {
                position += 1;
                if position == TOP {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    pub fn insert(&mut self, item: Entry, minimum: u32) -> Result<(), String> {
        if item.track.is_empty() {
            return Err("No track given".into());
        }
        if self.qualifies(item.score, item.song, item.level, &item.track, minimum)? {
            // The threshold limits new admissions. Existing results survive
            // until the database is saved and read again.
            let scores = self.by_song.entry((item.song, item.level)).or_default();
            scores.panel.take();
            let order = &mut scores.order;
            let at = order.partition_point(|&i| self.entries[i].score >= item.score);
            order.insert(at, self.entries.len());
            self.entries.push(item);
        }
        Ok(())
    }

    pub fn query(&self, filter: Filter, track: &str) -> Vec<usize> {
        // Original optional limit is decremented before emitting a row.
        // Zero wraps around and behaves like an unlimited query.
        let limit = filter.maximum.wrapping_sub(1) as usize;
        let mut matches = Vec::new();
        let accepts = |&i: &usize| {
            let e = &self.entries[i];
            e.level == filter.level
                && (!filter.by_player || e.player == filter.player)
                && (track.is_empty() || e.track == track)
        };
        if filter.by_song {
            matches.extend(
                self.for_song(filter.song, filter.level)
                    .iter()
                    .copied()
                    .filter(accepts)
                    .take(limit),
            );
        } else {
            matches.extend((0..self.entries.len()).filter(accepts));
            matches.sort_by_key(|&i| Reverse(self.entries[i].score));
            matches.truncate(limit);
        }
        matches
    }
}

impl ffi::PanelRow {
    // The caller supplies the localized columns for this row.
    pub fn append(
        &self,
        text: &mut String,
        entry: &Entry,
        score: &str,
        known: bool,
        player: &str,
        date: &str,
    ) {
        use std::fmt::Write;
        if self.first {
            text.push_str(&entry.track);
            text.push_str(":\n");
        }
        text.push_str(score);
        text.push('\t');
        if known {
            text.push_str(player);
        } else {
            let _ = write!(text, "Unknown player ID: {}", entry.player);
        }
        if entry.timestamp != 0 {
            text.push_str(" \t");
            text.extend(date.chars().map(|ch| if ch == ' ' { '\t' } else { ch }));
        }
        text.push('\n');
        if self.last {
            text.push('\n');
        }
    }
}

pub fn active(score: u32, category: Category) -> bool {
    score
        >= if category == Category::Singing {
            500
        } else {
            100
        }
}

fn award(best: Option<(Category, u32)>) -> Award {
    match best {
        None => Award::NoPlayer,
        Some((Category::Singing, 8001..)) => Award::HitSinger,
        Some((Category::Dancing, 8001..)) => Award::Maniac,
        Some((_, 8001..)) => Award::Virtuoso,
        Some((Category::Singing, 6001..)) => Award::LeadSinger,
        Some((Category::Dancing, 6001..)) => Award::Hoofer,
        Some((_, 6001..)) => Award::Rocker,
        Some((_, 4001..)) => Award::RisingStar,
        Some((_, 2001..)) => Award::Amateur,
        Some((Category::Dancing, _)) => Award::Loser,
        _ => Award::ToneDeaf,
    }
}

pub fn bar(score: u32, index: usize, count: usize) -> Bar {
    let spacing = 0.1 + 0.1 / count.max(1) as f32;
    Bar {
        x: spacing * (0.5 + index as f32 - 0.5 * count as f32),
        fraction: score as f32 / MAX_SCORE as f32,
    }
}
