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

pub struct Store {
    book: Book,
    board: Board,
    singers: Singers,
}

pub fn open_history(text: &Text) -> std::io::Result<Box<Store>> {
    let path =
        crate::library::native_path(&crate::assets::locations().config.bytes)?.join("database.xml");
    Ok(open_store(path.as_os_str().as_encoded_bytes(), text))
}

pub fn open_store(filename: &[u8], text: &Text) -> Box<Store> {
    let mut store = Box::new(Store {
        book: Book::new(filename),
        board: Board::default(),
        singers: Singers::default(),
    });
    match store.book.load(text) {
        Ok(true) => store.summary("Loaded", "from"),
        Ok(false) => (),
        Err(e) => store.log(Level::Error, "Error loading file=", &format!(", error={e}")),
    }
    store
}

impl Store {
    fn log(&self, level: Level, prefix: &str, suffix: &str) {
        let path = &self.book.filename;
        let label = crate::assets::locations().label_bytes(path);
        let path = label.as_deref().unwrap_or(path);
        record(
            System::DATABASE,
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
    pub fn mark_broken(&self, broken: bool) {
        self.store
            .index()
            .set_broken(self.playing.stage_song(), broken);
    }

    pub fn post_scores(&self) -> Result<bool, String> {
        let song = self.playing.stage_song();
        self.store.index().link(song.clone(), self.text)?;
        self.store
            .book
            .qualifies(&self.store.board, song, self.text, self.text.settings())
    }

    pub fn qualifies(&self) -> Result<bool, String> {
        self.store.book.qualifies(
            &self.store.board,
            self.playing.score_song(),
            self.text,
            self.text.settings(),
        )
    }

    pub fn submit(&mut self, entry: &mut ScoreEntry) -> Result<bool, String> {
        self.store.book.award(
            &mut self.store.board,
            entry,
            self.playing.score_song(),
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
