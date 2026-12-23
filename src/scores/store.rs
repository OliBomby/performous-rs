//! Own the scorebook and the results shared across the singing and player screens.
//! Only the live game saves on drop. Temporary books used for queries never write.
use super::types::{SongIndex, Text};
use super::{Board, Book};
use crate::logging::{
    record,
    types::{Level, System},
};
use crate::playback::Singers;
use crate::profiles::ScoreEntry;

pub(crate) struct Store {
    book: Book,
    board: Board,
    singers: Singers,
}

pub(crate) fn open_history(text: &Text) -> Store {
    let path = crate::assets::locations().config.join("database.xml");
    let mut store = Store {
        book: Book::new(path),
        board: Board::default(),
        singers: Singers::default(),
    };
    match store.book.load(text) {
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
    pub(crate) fn results(&mut self) -> (&mut Singers, &mut Board) {
        (&mut self.singers, &mut self.board)
    }
    pub(crate) fn players(&mut self) -> &mut crate::profiles::Profiles {
        self.book.players()
    }
    pub fn singers(&mut self) -> &mut Singers {
        &mut self.singers
    }
    pub fn scores(&self) -> &Board {
        &self.board
    }
}

impl crate::profiles::types::SongScores<'_> {
    pub(crate) fn mark_broken(&self, broken: bool) {
        if let Ok(song) = self.playing.stage_song() {
            self.store.index().set_broken(song, broken);
        }
    }

    pub(crate) fn link_song(&self) -> Result<(), String> {
        self.store
            .index()
            .link(self.playing.stage_song()?.clone(), self.text)
            .map(|_| ())
    }

    pub(crate) fn prepare_entry(&mut self) -> Result<bool, String> {
        self.store.book.prepare_entry(
            &mut self.store.board,
            self.playing.score_song()?,
            self.text,
            self.text.settings(),
        )
    }

    pub fn submit(&mut self, entry: &mut ScoreEntry) -> Result<bool, String> {
        self.store.book.award(
            &mut self.store.board,
            entry,
            self.playing.score_song()?,
            self.text,
            self.text.settings(),
        )
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.save();
    }
}
