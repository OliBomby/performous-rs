//! The scanner shares only the song index with the scorebook. Snapshot the
//! ID table before saving, releasing its read guard before filesystem I/O.
use super::{
    Board, History,
    ffi::{Chart, SongIndex, Text},
};
use crate::database::{decode, ffi::Records};
use crate::logging::{
    ffi::{Level, System},
    record,
};
use crate::profiles::Profiles;
use crate::{profiles::ScoreEntry, settings::Registry};
use cxx::SharedPtr;
use std::io;

pub struct Book {
    pub(super) filename: Vec<u8>,
    failed: bool,
    players: Profiles,
    history: History,
    pub(super) songs: SongIndex,
}

pub fn book(filename: &[u8]) -> Box<Book> {
    Box::new(Book::new(filename))
}

impl Book {
    pub(super) fn new(filename: &[u8]) -> Self {
        Self {
            filename: filename.to_vec(),
            failed: false,
            players: Profiles::default(),
            history: History::default(),
            songs: SongIndex::default(),
        }
    }

    pub fn song_index(&self) -> Box<SongIndex> {
        Box::new(self.songs.clone())
    }

    pub fn load(&mut self, text: &Text) -> Result<bool, String> {
        let result = self.read(text);
        // Keep the original file even if only the final score failed to
        // import. A later successful load must not clear an earlier failure.
        self.failed |= result.is_err();
        result
    }

    fn read(&mut self, text: &Text) -> Result<bool, String> {
        let path = crate::library::native_path(&self.filename).map_err(|e| e.to_string())?;
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(false);
        }
        let document = crate::xml::read_document(&self.filename, text.codecs())?;
        let rows = decode(&document)?;
        self.players
            .load(rows.players, text.settings())
            .map_err(|e| e.to_string())?;
        self.songs.restore(&rows.songs, text)?;
        let minimum = u32::from(
            text.settings()
                .read("game/highscore_minimum", crate::settings::ffi::Item::count)?,
        );
        self.history.restore(rows.scores, minimum)?;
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
        self.players.count()
    }

    pub fn total_scores(&self) -> usize {
        self.history.entries().len()
    }

    pub fn score_count(&self, song: u32, level: u16) -> usize {
        self.history.for_song(song, level).len()
    }

    pub fn top(&self, song: u32, level: u16) -> u32 {
        self.history.top(song, level)
    }

    pub fn reached(
        &self,
        board: &Board,
        song: u32,
        level: u16,
        minimum: u32,
    ) -> Result<bool, String> {
        let Some(row) = board.rows().first() else {
            return Ok(false);
        };
        row.eligible(&self.history, song, level, minimum)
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
                System::DATABASE,
                Level::Info,
                format!(
                    "Added new hiscore. Score={} on track={} for song id={song}, on level={level}",
                    row.score, row.track
                )
                .as_bytes(),
            );
        } else {
            self.missing_player();
        }

        board.advance();
        let qualifies = self.reached(board, song, level, minimum)?;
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
        let grouping = locale.grouping()?;
        let mut score = String::with_capacity(19);
        for line in rows {
            let entry = &self.history.entries()[line.index];
            let player = self.players.find(entry.player).first();
            let date = if entry.timestamp == 0 {
                String::new()
            } else {
                crate::catalog::format_date(locale, entry.timestamp, format, false)?
            };
            grouping.score_column(&mut score, entry.score);
            line.append(
                text,
                entry,
                &score,
                player.is_some(),
                player.map_or("", |p| &p.name),
                &date,
            );
        }
        Ok(())
    }
}

fn rules(settings: &Registry) -> Result<(u16, u32), String> {
    use crate::settings::ffi::Item;
    Ok((
        settings.read("game/difficulty", Item::count)?,
        settings.read("game/highscore_minimum", Item::count)?.into(),
    ))
}

fn invalid_song(chart: &Chart, reason: Option<&str>) {
    let mut message = format!(
        "Invalid song ID for song: artist={}, title={}",
        chart.info.artist, chart.info.title
    );
    if let Some(reason) = reason {
        message.push_str(", error=");
        message.push_str(reason);
    }
    record(System::DATABASE, Level::Error, message.as_bytes());
}

impl Book {
    // Browser rankings use object identity. Score entry and the panel also
    // work for a reloaded chart with the same collated artist and title.
    pub fn live_count(&self, song: &SharedPtr<Chart>, level: u16) -> Result<usize, &'static str> {
        Ok(self.score_count(self.songs.identify(song)?, level))
    }

    pub fn live_top(&self, song: &SharedPtr<Chart>, level: u16) -> Result<u32, &'static str> {
        let Some(chart) = song.as_ref() else {
            return Ok(0);
        };
        let id = self
            .songs
            .identify(song)
            .inspect_err(|reason| invalid_song(chart, Some(reason)))?;
        Ok(self.top(id, level))
    }

    pub fn qualifies(
        &self,
        board: &Board,
        song: &SharedPtr<Chart>,
        text: &Text,
        settings: &Registry,
    ) -> Result<bool, String> {
        let (level, minimum) = rules(settings)?;
        self.check_result(board, song, text, level, minimum)
    }

    fn check_result(
        &self,
        board: &Board,
        song: &SharedPtr<Chart>,
        text: &Text,
        level: u16,
        minimum: u32,
    ) -> Result<bool, String> {
        let Some(chart) = song.as_ref() else {
            return Ok(false);
        };
        if board.rows().is_empty() {
            return Ok(false);
        }
        let Some(id) = self.songs.lookup(chart, text)? else {
            invalid_song(chart, None);
            return Ok(false);
        };
        self.reached(board, id, level, minimum)
    }

    pub fn award(
        &mut self,
        board: &mut Board,
        entry: &mut ScoreEntry,
        song: &SharedPtr<Chart>,
        text: &Text,
        settings: &Registry,
    ) -> Result<bool, String> {
        let (level, minimum) = rules(settings)?;
        if board.rows().is_empty() {
            return Ok(false);
        }
        let Some(chart) = song.as_ref() else {
            board.advance();
            return Ok(false);
        };
        if let Some(id) = self.songs.lookup(chart, text)? {
            return self.submit(board, entry, id, level, minimum);
        }
        if self.players.selected_id().is_some() {
            invalid_song(chart, None);
        } else {
            self.missing_player();
        }
        board.advance();
        self.check_result(board, song, text, level, minimum)
    }

    fn missing_player(&self) {
        record(
            System::DATABASE,
            Level::Error,
            format!(
                "Cannot find player id for player={}",
                self.players.current_name()
            )
            .as_bytes(),
        );
    }

    pub fn live_panel(
        &self,
        song: &SharedPtr<Chart>,
        text: &Text,
        level: u16,
        format: &str,
    ) -> Result<String, String> {
        let mut label = String::new();
        if let Some(chart) = song.as_ref() {
            self.append_panel(chart, text, level, format, &mut label)
                .map_err(|error| error.to_string())?;
        }
        Ok(label)
    }
}
