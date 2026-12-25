//! Only the persistent scorebook belongs to the library.
//! Only the live game saves on drop. Temporary books used for queries never write.
use super::Book;
use super::types::{SongIndex, Text};
use crate::logging::{Level, System, record};
use crate::profiles::ScoreEntry;

pub(crate) struct Store {
    book: Book,
}

pub(crate) fn open_history(index: &SongIndex) -> Store {
    let path = crate::assets::locations().config.join("database.xml");
    let mut store = Store { book: Book::new(path) };
    store.book.songs = index.clone();
    match store.book.load(&Text) {
        Ok(true) => store.summary("Loaded", "from"),
        Ok(false) => (),
        Err(e) => store.log(Level::Error, "Error loading file=", &format!(", error={e}")),
    }
    store
}

impl Store {
    fn log(&self, level: Level, prefix: &str, suffix: &str) {
        let path = self.book.filename.as_os_str().as_encoded_bytes();
        let label = crate::assets::locations().label_bytes(path);
        let path = label.as_deref().unwrap_or(path);
        record(
            System::Database,
            level,
            &[prefix.as_bytes(), path, suffix.as_bytes()].concat(),
        );
    }

    fn summary(&self, action: &str, direction: &str) {
        let prefix = format!(
            "{action} {} players, {} songs, and {} hiscores {direction} ",
            self.book.player_count(),
            self.index().count(),
            self.book.total_scores()
        );
        self.log(Level::Info, &prefix, ".");
    }

    pub fn save(&self) {
        match self.book.save() {
            Ok(true) => self.summary("Saved", "to"),
            Ok(false) => self.log(Level::Error, "Skipping save after failing to read ", "."),
            Err(e) => self.log(Level::Error, "Error saving file=", &format!(", error={e}.")),
        }
    }

    pub fn index(&self) -> &SongIndex {
        &self.book.songs
    }
    pub fn history(&self) -> &Book {
        &self.book
    }
    pub(crate) fn players(&mut self) -> &mut crate::profiles::Profiles {
        self.book.players()
    }
}

impl crate::profiles::types::SongScores<'_> {
    pub(crate) fn mark_broken(&self, broken: bool) {
        if let Ok(song) = self.playing.stage_song() {
            self.store.index().set_broken(song, broken);
        }
    }

    pub(crate) fn prepare_entry(&mut self) -> Result<bool, String> {
        self.store.book.prepare_entry(
            &mut self.results.board,
            self.playing.score_song()?,
            &Text,
            crate::settings::desktop_settings(),
        )
    }

    pub fn submit(&mut self, entry: &mut ScoreEntry) -> Result<bool, String> {
        self.store.book.award(
            &mut self.results.board,
            entry,
            self.playing.score_song()?,
            &Text,
            crate::settings::desktop_settings(),
        )
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.save();
    }
}
