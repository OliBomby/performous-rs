//! The scanner shares only the song index with the scorebook. Snapshot the
//! ID table before saving, releasing its read guard before filesystem I/O.
use super::{
    Board, History,
    types::{Chart, SongIndex, Text},
};
use crate::database::{decode, types::Records};
use crate::library::Song;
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

fn invalid_song(chart: &Chart, reason: Option<&str>) {
    let mut message = format!(
        "Invalid song ID for song: artist={}, title={}",
        chart.info.artist, chart.info.title
    );
    if let Some(reason) = reason {
        message.push_str(", error=");
        message.push_str(reason);
    }
    record(System::Database, Level::Error, message.as_bytes());
}

impl Book {
    // Browser rankings use object identity. Score entry and the panel also
    // work for a reloaded chart with the same filename.
    pub(crate) fn live_count(&self, song: &Song, level: u16) -> Result<usize, &'static str> {
        Ok(self.score_count(self.songs.identify(song)?, level))
    }

    pub(crate) fn live_top(&self, song: &Song, level: u16) -> Result<u32, &'static str> {
        let id = self.songs.identify(song).inspect_err(|reason| {
            invalid_song(&song.read(), Some(reason));
        })?;
        Ok(self.top(id, level))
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
            invalid_song(&chart, None);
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
            invalid_song(&chart, None);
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
