//! The scanner shares only the song index with the scorebook. Snapshot the
//! ID table before saving, releasing its read guard before filesystem I/O.
use super::{
    Board, History,
    types::{Chart, SongIndex, Text},
};
use crate::database::{decode, types::Records};
use crate::library::{Live, Song};
use crate::logging::{
    record,
    types::{Level, System},
};
use crate::profiles::Profiles;
use crate::{profiles::ScoreEntry, settings::Registry};
use std::{io, path::PathBuf};

pub struct Book {
    pub(super) filename: PathBuf,
    failed: bool,
    players: Profiles,
    history: History,
    pub(super) songs: SongIndex,
}

impl Book {
    pub fn new(filename: impl Into<PathBuf>) -> Self {
        Self {
            filename: filename.into(),
            failed: false,
            players: Profiles::default(),
            history: History::default(),
            songs: SongIndex::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn song_index(&self) -> SongIndex {
        self.songs.clone()
    }

    pub fn load(&mut self, text: &Text) -> Result<bool, String> {
        let result = self.read(text);
        // Keep the original file even if only the final score failed to
        // import. A later successful load must not clear an earlier failure.
        self.failed |= result.is_err();
        result
    }

    fn read(&mut self, text: &Text) -> Result<bool, String> {
        if !self.filename.try_exists().map_err(|e| e.to_string())? {
            return Ok(false);
        }
        let document = crate::xml::read_document(&self.filename)?;
        let rows = decode(&document)?;
        self.players
            .load(rows.players, text.settings())
            .map_err(|e| e.to_string())?;
        self.songs.restore(&rows.songs, text)?;
        self.history.restore(rows.scores)?;
        Ok(true)
    }

    pub fn snapshot(&self) -> Records {
        Records {
            players: self.players.saved_players(),
            songs: self.songs.saved_songs(),
            scores: self.history.saved_scores(),
        }
    }

    pub fn save(&self) -> io::Result<bool> {
        if self.failed {
            return Ok(false);
        }
        self.snapshot().save(&self.filename)?;
        Ok(true)
    }

    pub(crate) fn profiles(&self) -> &Profiles {
        &self.players
    }

    pub fn players(&mut self) -> &mut Profiles {
        &mut self.players
    }

    pub fn player_count(&self) -> usize {
        self.players.entries().len()
    }

    pub(crate) fn total_scores(&self) -> usize {
        self.history.entries().len()
    }

    pub fn score_count(&self, song: u32, level: u16) -> usize {
        self.history.for_song(song, level).len()
    }

    pub fn top(&self, song: u32, level: u16) -> u32 {
        self.history.top(song, level)
    }

    /// Rankings mix tracks, but each track has its own high-score cutoff.
    /// Check again after each award because it may have filled the last slot.
    pub fn seek_eligible(
        &self,
        board: &mut Board,
        song: u32,
        level: u16,
        minimum: u32,
    ) -> Result<bool, String> {
        while let Some(row) = board.rows().first() {
            if row.eligible(&self.history, song, level, minimum)? {
                return Ok(true);
            }
            board.advance();
        }
        Ok(false)
    }

    pub fn credit(
        &mut self,
        board: &Board,
        song: u32,
        level: u16,
        minimum: u32,
    ) -> Result<bool, String> {
        let Some(row) = board.rows().first() else {
            return Ok(false);
        };
        let Some(player) = self.players.selected_id() else {
            return Ok(false);
        };
        row.record(&mut self.history, player, song, level, minimum)?;
        Ok(true)
    }

    /// Credit the highlighted player before ranking the next row. In a tie,
    /// the first award can fill the last remaining place on that track.
    pub fn submit(
        &mut self,
        board: &mut Board,
        entry: &mut ScoreEntry,
        song: u32,
        level: u16,
        minimum: u32,
    ) -> Result<bool, String> {
        let Some(row) = board.rows().first() else {
            return Ok(false);
        };
        if self.credit(board, song, level, minimum)? {
            record(
                System::Database,
                Level::Info,
                format!(
                    "Added new hiscore. Score={} on track={} for song id={song}, on level={level}",
                    row.score, row.track
                )
                .as_bytes(),
            );
        } else {
            self.missing_player();
            // Keep the current score on screen so the player can retry.
            return Ok(true);
        }

        board.advance();
        let qualifies = self.seek_eligible(board, song, level, minimum)?;
        Ok(entry.next_score(qualifies, &mut self.players))
    }

    pub(crate) fn append_panel(
        &self,
        chart: &Chart,
        locale: &Text,
        level: u16,
        format: &str,
        text: &mut String,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(song) = self.songs.lookup(chart, locale)? else {
            return Ok(());
        };
        let rows = self.history.panel(song, level);
        if rows.is_empty() {
            return Ok(());
        }
        let mut score = String::with_capacity(19);
        let mut dates = crate::catalog::DateColumn::new(format);
        for line in rows {
            let entry = &self.history.entries()[line.index];
            let player = self.players.find(entry.player).first();
            let date = if entry.timestamp == 0 {
                ""
            } else {
                dates.display(entry.timestamp, false)?
            };
            crate::catalog::NUMBERS.score_column(&mut score, entry.score);
            line.append(
                text,
                entry,
                &score,
                player.is_some(),
                player.map_or("", |p| &p.name),
                date,
            );
        }
        Ok(())
    }
}

fn rules(settings: &Registry) -> Result<(u16, u32), String> {
    use crate::settings::types::Item;
    Ok((
        settings.read("game/difficulty", Item::count)?,
        settings.read("game/highscore_minimum", Item::count)?.into(),
    ))
}

fn invalid_song(chart: &Chart) {
    record(
        System::Database,
        Level::Error,
        format!(
            "Invalid song ID for song: artist={}, title={}",
            chart.info.artist, chart.info.title
        )
        .as_bytes(),
    );
}

impl Book {
    // A row retains its persistent ID even after the scanner replaces its chart.
    pub(crate) fn live_count(&self, row: &Live, level: u16) -> usize {
        self.score_count(row.id, level)
    }

    pub(crate) fn live_top(&self, row: &Live, level: u16) -> u32 {
        self.top(row.id, level)
    }

    pub(crate) fn prepare_entry(
        &self,
        board: &mut Board,
        song: &Song,
        text: &Text,
        settings: &Registry,
    ) -> Result<bool, String> {
        let (level, minimum) = rules(settings)?;
        let chart = song.read();
        if board.rows().is_empty() {
            return Ok(false);
        }
        let Some(id) = self.songs.lookup(&chart, text)? else {
            invalid_song(&chart);
            return Ok(false);
        };
        self.seek_eligible(board, id, level, minimum)
    }

    pub(crate) fn award(
        &mut self,
        board: &mut Board,
        entry: &mut ScoreEntry,
        song: &Song,
        text: &Text,
        settings: &Registry,
    ) -> Result<bool, String> {
        let (level, minimum) = rules(settings)?;
        if board.rows().is_empty() {
            return Ok(false);
        }
        let chart = song.read();
        if let Some(id) = self.songs.lookup(&chart, text)? {
            return self.submit(board, entry, id, level, minimum);
        }
        if self.players.selected_id().is_some() {
            invalid_song(&chart);
        } else {
            self.missing_player();
        }
        board.advance();
        Ok(false)
    }

    fn missing_player(&self) {
        record(
            System::Database,
            Level::Error,
            format!(
                "Cannot find player id for player={}",
                self.players.current_name()
            )
            .as_bytes(),
        );
    }
}

#[test]
fn rankings_survive_playing_an_older_copy_of_a_rescanned_chart() {
    use crate::library::empty_chart;
    let mut book = Book::new("unused");
    let load = |name: &str| {
        let mut chart = empty_chart(0);
        chart.filename = name.into();
        let song = Song::new(chart);
        let id = book.songs.link(song.clone(), &Text).unwrap();
        Live { id, song }
    };
    let queued = load("first/song.txt");
    let current = load("first/song.txt");
    let other = load("second/song.txt");
    assert_eq!(current.id, queued.id);
    assert_ne!(current.song, queued.song);
    assert_ne!(current.id, other.id);

    // Score entry still sees the queued chart. A rescan can replace either
    // object in the catalog while the browser is holding its snapshot.
    let id = book
        .songs
        .lookup(&queued.song.read(), &Text)
        .unwrap()
        .unwrap();
    book.history
        .insert(
            crate::database::types::Score {
                song: id,
                track: "vocals".into(),
                level: 1,
                score: 9750,
                ..Default::default()
            },
            0,
        )
        .unwrap();
    for row in [&queued, &current] {
        assert_eq!(book.live_top(row, 1), 9750);
        assert_eq!(book.live_count(row, 1), 1);
    }
    assert_eq!(book.live_top(&other, 1), 0);
    assert_eq!(book.live_count(&current, 0), 0);
}

#[test]
fn returning_to_the_browser_reorders_rankings_after_scoring() {
    use crate::{
        browser::{
            new_browser,
            types::{Order, SongAccess},
        },
        library::{empty_chart, store},
    };
    crate::settings::install_catalog_test_settings();
    for order in [Order::Score, Order::MostSung] {
        let store = store();
        for id in [1, 2] {
            store.publish(id, Song::new(empty_chart(id as i32)));
        }
        let mut book = Book::new("unused");
        let add = |book: &mut Book, song, score| {
            book.history
                .insert(
                    super::types::Entry {
                        song,
                        score,
                        track: "vocals".into(),
                        ..Default::default()
                    },
                    0,
                )
                .unwrap();
        };
        add(&mut book, 1, 7000);
        let mut browser = new_browser(order as u16);
        let access = SongAccess {
            store: &store,
            book: &book,
            charts: &Text,
        };
        browser.refresh(&access).unwrap();
        browser.update(&access).unwrap();
        assert_eq!(browser.visible(), [0, 1]);
        add(&mut book, 2, 9000);
        add(&mut book, 2, 8000);
        let access = SongAccess {
            store: &store,
            book: &book,
            charts: &Text,
        };
        browser.search(&access, "").unwrap();
        browser.update(&access).unwrap();
        assert_eq!(browser.visible(), [1, 0]);
        assert_eq!(browser.target(), 1);
    }
}
