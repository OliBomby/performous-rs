//! Entry points for native integration tests that need real ICU and Song instances.
use crate::{
    animation::{replay_time, resume_time},
    playlist::{NowPlaying, now_playing},
    profiles::{Profiles, ScoreEntry, ffi::SongScores},
};
use native::ScoreFixture;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "profiles")]
mod native {
    extern "C++" {
        include!("scorehost.hh");
        #[namespace = "highscores"]
        type Store = crate::scores::Store;
        include!("performous-core/src/library.rs.h");
        #[namespace = "library"]
        type Song = crate::library::Song;
        #[namespace = "catalog"]
        type Text = crate::catalog::ffi::Text;
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
    }
    extern "C++" {
        include!("performous-core/src/database.rs.h");
        #[namespace = "saved"]
        type Player = crate::database::ffi::Player;
    }

    struct ScoreFixture<'a> {
        store: &'a mut Store,
        playing: &'a NowPlaying,
        text: &'a Text,
    }

    #[namespace = "playlist"]
    extern "Rust" {
        type NowPlaying;
        fn now_playing() -> Box<NowPlaying>;
        #[cxx_name = "select_song"]
        fn select_copy(self: &mut NowPlaying, song: &Song);
        fn begin_entry(self: &mut NowPlaying);
    }

    extern "Rust" {
        #[namespace = "animation"]
        fn replay_time(nanoseconds: i64);
        #[namespace = "animation"]
        fn resume_time();

        #[derive(ExternType)]
        type ScoreEntry;
        fn score_entry() -> Box<ScoreEntry>;
        fn post_scores(self: &mut ScoreFixture) -> Result<bool>;
        fn qualifies(self: &mut ScoreFixture) -> Result<bool>;
        fn submit(self: &mut ScoreFixture, entry: &mut ScoreEntry) -> Result<bool>;
        fn mark_broken(self: &mut ScoreFixture, broken: bool);
        fn type_name(
            self: &mut ScoreEntry,
            players: &mut Profiles,
            locale: &Text,
            text: &[u8],
            backspace: bool,
        );
        fn advance(self: &mut Profiles, delta: isize) -> usize;
        fn current_name(self: &Profiles) -> &str;

        #[derive(ExternType)]
        type Profiles;
        fn new_profiles() -> Box<Profiles>;
        fn load(self: &mut Profiles, players: Vec<Player>, settings: &Registry) -> Result<()>;
        fn count(self: &Profiles) -> usize;
    }
}

fn score_entry() -> Box<ScoreEntry> {
    Box::new(crate::profiles::score_entry())
}

fn new_profiles() -> Box<Profiles> {
    Box::default()
}

impl ScoreFixture<'_> {
    fn scores(&mut self) -> SongScores<'_> {
        SongScores {
            store: self.store,
            playing: self.playing,
            text: self.text,
        }
    }

    fn post_scores(&mut self) -> Result<bool, String> {
        self.scores().post_scores()
    }

    fn qualifies(&mut self) -> Result<bool, String> {
        self.scores().qualifies()
    }

    fn submit(&mut self, entry: &mut ScoreEntry) -> Result<bool, String> {
        self.scores().submit(entry)
    }

    fn mark_broken(&mut self, broken: bool) {
        self.scores().mark_broken(broken);
    }
}
