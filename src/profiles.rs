//! Saved player profiles and the circular selection shown after a song.
//! Visible indices remain valid across insertions until the next UI update.
use crate::{animation::Animation, input::types::NavButton};
use types::{Action, Profile, Prompt};
mod screen;
use screen::EntryView;
pub(crate) use screen::PlayerScreen;
pub use screen::{Avatar, Avatars, PlayerArt};
use std::collections::BTreeMap;

pub mod types {
    pub(crate) use crate::{
        catalog::types::Text, database::types::Player, playlist::NowPlaying, scores::Store,
        settings::Registry,
    };

    // The live chart and the chart retained for player entry can differ.
    pub(crate) struct SongScores<'a> {
        pub store: &'a mut Store,
        pub playing: &'a NowPlaying,
        pub text: &'a Text,
    }

    pub(crate) use crate::graph::types::{DrawState, Painter};
    pub(crate) use crate::textures::types::{Layout, Uv};

    pub struct Profile {
        pub id: u32,
        pub name: String,
        pub picture: String,
        pub path: Vec<u8>,
    }

    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Action {
        Idle,
        Songs,
        Save,
        Create,
        Pause,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    pub enum Prompt {
        Empty,
        NewPlayer,
        NoScore,
        Player,
    }
    #[derive(Default)]
    pub struct Labels {
        pub empty: String,
        pub hint: String,
        pub create: String,
        pub no_score: String,
        pub change: String,
        pub name: String,
        pub type_hint: String,
        pub query: String,
    }
}

#[derive(Default)]
pub struct Profiles {
    entries: Vec<Profile>,
    by_id: BTreeMap<u32, usize>,
    visible: Vec<usize>,
    selection: usize,
    dirty: bool,
}

pub fn new_profiles() -> Profiles {
    Profiles::default()
}

impl Profile {
    fn picture_path(
        &self,
        installation: &crate::assets::Installation,
        theme: &str,
    ) -> std::io::Result<Vec<u8>> {
        use crate::{
            assets,
            logging::{
                record,
                types::{Level, System},
            },
        };
        let name =
            std::path::Path::new("pictures").join(assets::from_narrow(self.picture.as_bytes())?);
        if name.is_absolute() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "findFile expects a filename without path.",
            ));
        }
        let file = installation.resource(theme, name.as_os_str().as_encoded_bytes())?;
        if file.bytes.is_empty() {
            let mut line = format!(
                "Error finding player picture for player {}, id={}, exception=Cannot find file \"",
                self.name, self.id
            )
            .into_bytes();
            line.extend(assets::narrow(name.into())?);
            line.extend_from_slice(b"\" in Performous theme or data folders.");
            record(System::Database, Level::Error, &line);
        }
        Ok(file.bytes)
    }
}

impl Profiles {
    pub fn load(
        &mut self,
        players: Vec<types::Player>,
        settings: &types::Registry,
    ) -> std::io::Result<()> {
        let start = self.entries.len();
        self.restore(players);
        for player in &mut self.entries[start..] {
            if !player.picture.is_empty() {
                let theme = settings.setting("game/theme");
                let theme = theme.get();
                player.path =
                    player.picture_path(crate::assets::installation()?, theme.enum_name())?;
            }
        }
        self.show_all();
        Ok(())
    }

    /// Only newly admitted profiles need picture resolution.
    pub fn restore(&mut self, players: Vec<types::Player>) -> &[Profile] {
        let start = self.entries.len();
        self.entries.reserve(players.len());
        for player in players {
            self.add(player.name, player.picture, player.has_id, player.id);
        }
        &self.entries[start..]
    }

    pub fn saved_players(&self) -> Vec<types::Player> {
        self.by_id
            .values()
            .map(|&i| {
                let profile = &self.entries[i];
                types::Player {
                    id: profile.id,
                    has_id: true,
                    name: profile.name.clone(),
                    picture: profile.picture.clone(),
                }
            })
            .collect()
    }

    pub fn add(&mut self, name: String, picture: String, has_id: bool, requested: u32) -> u32 {
        self.dirty = true;
        let id = if has_id && !self.by_id.contains_key(&requested) {
            requested
        } else {
            let mut next = self
                .by_id
                .last_key_value()
                .map_or(0, |(&id, _)| id.wrapping_add(1));
            // An imported profile can already have u32::MAX. Skip occupied IDs after wraparound.
            while self.by_id.contains_key(&next) {
                next = next.wrapping_add(1);
            }
            next
        };
        self.by_id.insert(id, self.entries.len());
        self.entries.push(Profile {
            id,
            name,
            picture,
            path: Vec::new(),
        });
        id
    }

    /// The resolved image path is only valid on this installation.
    /// The XML file retains the original picture name.
    pub fn resolve_picture(&mut self, id: u32, path: &[u8]) {
        if let Some(&i) = self.by_id.get(&id) {
            self.entries[i].path = path.to_vec();
        }
    }

    pub fn picture(&self, position: isize) -> &[u8] {
        self.at(position).first().map_or(&[], |p| p.path.as_slice())
    }

    pub fn current_name(&self) -> &str {
        self.visible
            .get(self.selection)
            .map_or("", |&i| self.entries[i].name.as_str())
    }

    /// The game credits the first ID with this name even if another
    /// profile with the same name was highlighted.
    pub fn selected_id(&self) -> Option<u32> {
        self.named(self.current_name())
    }

    pub fn avatars(&self) -> Avatars {
        avatars(self.selection as f64, self.count())
    }

    fn filter_by<E>(&mut self, mut matches: impl FnMut(&str) -> Result<bool, E>) {
        self.refill(|entries, by_id, visible| {
            visible.reserve(by_id.len());
            for &i in by_id.values() {
                match matches(&entries[i].name) {
                    Ok(true) => visible.push(i),
                    Ok(false) => (),
                    Err(_) => {
                        visible.clear();
                        visible.extend(by_id.values().copied());
                        break;
                    }
                }
            }
        });
    }

    fn filter(&mut self, text: &str) -> NameChoice {
        if text.is_empty() {
            self.show_all();
            return NameChoice::Existing;
        }
        if let Ok(mut search) = crate::encoding::Matcher::new(text) {
            self.filter_by(|name| {
                if name == text {
                    Ok(true)
                } else {
                    search.matches(name.as_bytes())
                }
            });
        } else {
            self.show_all();
        }
        // Prefer an exact name even if a longer name was highlighted before typing.
        if let Some(position) = self
            .visible
            .iter()
            .position(|&i| self.entries[i].name == text)
        {
            self.selection = position;
            NameChoice::Existing
        } else {
            NameChoice::Create
        }
    }

    pub fn show_all(&mut self) {
        self.refill(|_, by_id, visible| visible.extend(by_id.values().copied()));
    }

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn entries(&self) -> &[Profile] {
        &self.entries
    }

    pub fn ordered(&self) -> Vec<usize> {
        self.by_id.values().copied().collect()
    }

    pub fn named(&self, name: &str) -> Option<u32> {
        self.by_id
            .iter()
            .find_map(|(&id, &index)| (self.entries[index].name == name).then_some(id))
    }

    pub fn find(&self, id: u32) -> &[Profile] {
        self.by_id
            .get(&id)
            .map_or(&[], |&i| std::slice::from_ref(&self.entries[i]))
    }

    pub fn apply_filter(&mut self, indices: &[usize]) -> usize {
        self.refill(|entries, _, visible| {
            visible.extend(indices.iter().copied().filter(|&i| i < entries.len()));
        })
    }

    // Reuse the visible list on each keystroke. Keep the selected name
    // borrowed from the entries so the first matching ID wins on ties.
    fn refill(
        &mut self,
        fill: impl FnOnce(&[Profile], &BTreeMap<u32, usize>, &mut Vec<usize>),
    ) -> usize {
        let old = self
            .visible
            .get(self.selection)
            .map(|&i| self.entries[i].name.as_str());
        self.visible.clear();
        fill(&self.entries, &self.by_id, &mut self.visible);
        self.selection = old
            .filter(|s| !s.is_empty())
            .and_then(|name| {
                self.visible
                    .iter()
                    .position(|&i| self.entries[i].name == name)
            })
            .unwrap_or(0);
        self.dirty = false;
        self.selection
    }

    pub fn count(&self) -> usize {
        self.visible.len()
    }

    pub fn at(&self, position: isize) -> &[Profile] {
        if self.visible.is_empty() {
            return &[];
        }
        let pos = position.rem_euclid(self.visible.len() as isize) as usize;
        std::slice::from_ref(&self.entries[self.visible[pos]])
    }

    pub fn advance(&mut self, delta: isize) -> usize {
        if !self.visible.is_empty() {
            self.selection = (self.selection as i128 + delta as i128)
                .rem_euclid(self.visible.len() as i128) as usize;
        }
        self.selection
    }

    pub fn selection(&self) -> usize {
        self.selection
    }
}

// Only partial matches add a create option to the player carousel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NameChoice {
    Existing,
    Create,
    PartialMatch,
}

impl NameChoice {
    fn advance(&mut self, players: &mut Profiles, delta: isize) {
        // Slot zero creates the typed name. The other slots are saved profiles.
        let slot = match self {
            Self::Existing => {
                players.advance(delta);
                return;
            }
            Self::Create => 0,
            Self::PartialMatch => players.selection() + 1,
        };
        let next = (slot as isize + delta).rem_euclid(players.count() as isize + 1);
        if next == 0 {
            *self = Self::Create;
        } else {
            players.selection = next as usize - 1;
            *self = Self::PartialMatch;
        }
    }
}

/// Entering a score starts one countdown. Any event, even one that does
/// not edit the text, cancels automatic dismissal for the rest of the screen.
pub struct ScoreEntry {
    labels: types::Labels,
    view: EntryView,
    dirty: bool,
    search: String,
    choice: NameChoice,
    timeout: Animation,
    interacted: bool,
}

pub fn score_entry() -> ScoreEntry {
    ScoreEntry {
        labels: types::Labels::default(),
        view: EntryView::default(),
        dirty: true,
        search: String::new(),
        choice: NameChoice::Existing,
        timeout: Animation::new(0.0, 1.0),
        interacted: false,
    }
}

impl ScoreEntry {
    pub(crate) fn localize(&mut self, labels: types::Labels) {
        self.labels = labels;
        self.dirty = true;
    }

    // The prompts, score and portraits are static between input events.
    // Keep localized strings until navigation, editing or a new result.
    fn view<E>(
        &mut self,
        players: &Profiles,
        row: Option<&crate::scores::types::Placement>,
        points: impl FnOnce(u32) -> Result<String, E>,
    ) -> Result<&EntryView, E> {
        if !self.dirty {
            return Ok(&self.view);
        }

        let labels = &self.labels;
        let mut view = EntryView::default();
        match (self.prompt(players.count() == 0, row.is_some()), row) {
            (Prompt::Empty, _) => {
                view.song.clone_from(&labels.empty);
                view.order.clone_from(&labels.hint);
            }
            (Prompt::NewPlayer, _) => {
                view.song.clone_from(&labels.create);
                view.order = format!("{}\n", self.search);
                if players.count() > 0 {
                    view.order.push_str(&labels.change);
                }
            }
            (Prompt::Player, Some(score)) => {
                view.song = format!("{}\n{}", score.track, points(score.score)?);
                view.order = format!(
                    "{}\n{} {}\n\n",
                    labels.change,
                    labels.name,
                    players.current_name()
                );
                if self.search.is_empty() {
                    view.order.push_str(&labels.type_hint);
                } else {
                    view.order.push_str(&labels.query);
                    view.order.push(' ');
                    view.order.push_str(&self.search);
                    view.order.push('\n');
                }
                view.avatars = players.avatars();
            }
            _ => view.song.clone_from(&labels.no_score),
        }
        self.view = view;
        self.dirty = false;
        Ok(&self.view)
    }

    fn clear_filter(&mut self, players: &mut Profiles) {
        if !self.search.is_empty() {
            self.search.clear();
            self.choice = NameChoice::Existing;
            players.show_all();
        }
    }

    pub fn start(&mut self, timeout: u32, players: &mut Profiles) {
        self.dirty = true;
        self.clear_filter(players);
        self.interacted = false;
        self.timeout.restart(f64::from(timeout));
    }

    pub fn expired(&self) -> bool {
        self.timeout.get() == 0.0 && !self.interacted
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub(crate) fn type_name(&mut self, players: &mut Profiles, text: &[u8], backspace: bool) {
        if self.edit(text, backspace) {
            self.choice = players.filter(&self.search);
        }
    }

    pub fn control(&mut self, button: NavButton, players: &mut Profiles, score: bool) -> Action {
        let action = self.navigate(button, players, score);
        if action == Action::Create {
            self.choice = players.filter(&self.search);
        }
        action
    }

    pub fn edit(&mut self, text: &[u8], backspace: bool) -> bool {
        self.dirty = true;
        self.interacted = true;
        if backspace {
            self.search.pop().is_some()
        } else if let Ok(text) = std::str::from_utf8(text) {
            self.search.push_str(text);
            !text.is_empty()
        } else {
            false
        }
    }

    pub fn prompt(&self, empty: bool, score: bool) -> Prompt {
        if !score {
            Prompt::NoScore
        } else if !empty && self.choice != NameChoice::Create {
            Prompt::Player
        } else if self.search.trim().is_empty() {
            Prompt::Empty
        } else {
            Prompt::NewPlayer
        }
    }

    pub fn navigate(&mut self, button: NavButton, players: &mut Profiles, score: bool) -> Action {
        self.dirty = true;
        use NavButton as B;
        self.interacted = true;
        let empty = players.count() == 0;
        let delta = match button {
            B::Cancel if self.search.is_empty() => return Action::Songs,
            B::Cancel => {
                self.clear_filter(players);
                return Action::Idle;
            }
            // Events may still arrive after the last score was committed.
            B::Start => {
                return match self.prompt(empty, score) {
                    Prompt::Empty | Prompt::NoScore => Action::Idle,
                    Prompt::NewPlayer => {
                        players.add(self.search.clone(), String::new(), false, 0);
                        Action::Create
                    }
                    Prompt::Player => Action::Save,
                };
            }
            _ if empty => return Action::Idle,
            B::Pause => return Action::Pause,
            B::Left | B::Up => -1,
            B::Right | B::Down => 1,
            B::MoreUp => -10,
            B::MoreDown => 10,
            _ => return Action::Idle,
        };
        self.choice.advance(players, delta);
        Action::Idle
    }

    pub(crate) fn next_score(&mut self, qualifies: bool, players: &mut Profiles) -> bool {
        self.dirty = true;
        if qualifies {
            self.clear_filter(players);
        }
        qualifies
    }
}

impl Avatar {
    pub fn place(&self, image: &mut types::Layout) {
        image
            .middle(self.x)
            .bottom_at(self.bottom)
            .fit_inside(self.size, self.size);
    }

    pub fn reflect(&self, image: &mut types::Layout) -> types::Uv {
        image.top_at(self.top);
        types::Uv {
            left: 0.,
            top: 1.,
            right: 1.,
            bottom: 0.,
        }
    }
}

pub fn avatars(position: f64, count: usize) -> Avatars {
    let mut list = Avatars::default();
    list.count = count.min(list.items.len());
    // The integer truncation happens after the subtraction in the original.
    let base = (position + 1.5) - 1.0;
    let shift = position - base;
    for (i, avatar) in list.items[..list.count].iter_mut().enumerate() {
        let offset = i as isize - 2;
        let slot = offset + 3_usize.saturating_sub(count) as isize;
        let diff = if slot == 0 {
            ((0.5 - shift.abs()) * 0.07) as f32
        } else {
            0.0
        };
        let y = 0.27 + 0.5 * diff;
        *avatar = Avatar {
            index: (base as isize).saturating_add(offset),
            x: (f64::from(-0.2_f32) + f64::from(0.17_f32) * (slot as f64 - shift)) as f32,
            bottom: y - 0.2 * diff,
            top: y + 0.2 * diff,
            size: 0.14 + diff,
        };
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;
    use NavButton as B;

    #[test]
    fn player_view_preserves_spacing_and_updates_after_search_and_score_changes() {
        let mut entry = score_entry();
        let mut players = new_profiles();
        entry.localize(types::Labels {
            empty: "Empty".into(),
            hint: "Enter name".into(),
            create: "Create".into(),
            no_score: "Done".into(),
            change: "Change".into(),
            name: "Name:".into(),
            type_hint: "Type".into(),
            query: "Search:".into(),
        });
        let mut board = crate::scores::Board::default();
        board.instrument(
            4500,
            crate::input::types::DevType::Guitar,
            "Bass Hard".into(),
            "Bass",
        );
        let row = board.rows().first();
        let points = |n| Ok::<_, ()>(format!("{n} pts"));
        let view = entry.view(&players, row, points).unwrap();
        assert_eq!(
            (&*view.song, &*view.order, view.avatars.count),
            ("Empty", "Enter name", 0)
        );
        entry.edit("Zoë".as_bytes(), false);
        let view = entry.view(&players, row, points).unwrap();
        assert_eq!((&*view.song, &*view.order), ("Create", "Zoë\n"));
        assert_eq!(entry.navigate(B::Start, &mut players, true), Action::Create);
        players.show_all();
        assert!(entry.view(&players, row, |_| Err(())).is_err());
        let view = entry.view(&players, row, points).unwrap();
        assert_eq!(view.song, "Bass Hard\n4500 pts");
        assert_eq!(view.order, "Change\nName: Zoë\n\nSearch: Zoë\n");
        assert_eq!(view.avatars.count, 1);
        assert!(entry.view(&players, row, |_| Err(())).is_ok());
        entry.next_score(true, &mut players);
        let view = entry.view(&players, row, points).unwrap();
        assert_eq!(view.order, "Change\nName: Zoë\n\nType");
        entry.next_score(false, &mut players);
        let view = entry.view(&players, None, points).unwrap();
        assert_eq!(
            (&*view.song, &*view.order, view.avatars.count),
            ("Done", "", 0)
        );
    }

    #[test]
    fn score_entry_filters_one_unicode_scalar_at_a_time() {
        let mut entry = score_entry();
        let mut players = new_profiles();
        entry.start(10, &mut players);
        assert_eq!(entry.prompt(true, true), Prompt::Empty);
        assert!(entry.edit("Zoë夏".as_bytes(), false));
        assert!(entry.edit(&[], true));
        assert!(!entry.edit(&[0x80], false));
        assert_eq!(entry.search(), "Zoë");
        assert_eq!(entry.prompt(true, true), Prompt::NewPlayer);
        assert_eq!(entry.navigate(B::Start, &mut players, true), Action::Create);
        assert!(entry.next_score(true, &mut players));
        assert_eq!(players.current_name(), "Zoë");
        assert_eq!(entry.search(), "");
        assert_eq!(entry.prompt(false, true), Prompt::Player);
        assert_eq!(entry.navigate(B::Start, &mut players, true), Action::Save);
        assert!(!entry.next_score(false, &mut players));
        assert_eq!(entry.prompt(false, false), Prompt::NoScore);
        assert_eq!(entry.navigate(B::Start, &mut players, false), Action::Idle);
        players.apply_filter(&[]);
        assert_eq!(entry.navigate(B::Start, &mut players, false), Action::Idle);
    }

    #[test]
    fn a_partial_name_can_be_created_or_switched_to_an_existing_player() {
        crate::collation::publish("en", "en").unwrap();
        let mut book = crate::scores::Book::new("unused");
        let mut board = crate::scores::Board::default();
        board.instrument(
            4500,
            crate::input::types::DevType::Guitar,
            "Bass Hard".into(),
            "Bass",
        );
        board.rank();
        let mut entry = score_entry();
        let players = book.players();
        players.add("Alexandra".into(), String::new(), true, 7);
        players.show_all();
        entry.type_name(players, b"Alex", false);
        assert_eq!(entry.prompt(false, true), Prompt::NewPlayer);
        entry.control(B::Right, players, true);
        assert_eq!(entry.prompt(false, true), Prompt::Player);
        assert_eq!(players.current_name(), "Alexandra");
        assert_eq!(entry.control(B::Start, players, true), Action::Save);
        entry.control(B::Left, players, true);
        assert_eq!(entry.control(B::Start, players, true), Action::Create);
        assert_eq!(players.current_name(), "Alex");
        assert!(!book.submit(&mut board, &mut entry, 12, 1, 2000).unwrap());
        assert_eq!(book.snapshot().scores[0].player, 8);

        let players = book.players();
        entry.start(10, players);
        players.advance(1);
        assert_eq!(players.current_name(), "Alexandra");
        entry.type_name(players, b"Alex", false);
        assert_eq!(entry.control(B::Start, players, true), Action::Save);
        assert_eq!(players.selected_id(), Some(8));
        assert_eq!(players.entries().len(), 2);
    }

    #[test]
    fn score_entry_refuses_empty_and_whitespace_only_names() {
        let mut players = new_profiles();
        let mut entry = score_entry();
        for text in ["", "  ", "　"] {
            entry.type_name(&mut players, text.as_bytes(), false);
            assert_eq!(entry.control(B::Start, &mut players, true), Action::Idle);
            assert_eq!(entry.prompt(true, true), Prompt::Empty);
            assert!(players.entries().is_empty());
        }
    }

    #[test]
    fn entry_timeout_cancels_on_any_event_and_restarts_on_entry() {
        WALL.set(0);
        let mut entry = score_entry();
        let mut players = new_profiles();
        entry.start(2, &mut players);
        WALL.set(1_000_000_000);
        assert!(!entry.expired());
        WALL.set(2_000_000_000);
        assert!(entry.expired());
        entry.start(0, &mut players);
        assert!(!entry.edit(&[], false));
        assert!(!entry.expired());
        entry.start(0, &mut players);
        assert_eq!(entry.navigate(B::Pause, &mut players, true), Action::Idle);
        assert!(!entry.expired());
        entry.edit(b"ab", false);
        assert_eq!(entry.navigate(B::Cancel, &mut players, true), Action::Idle);
        assert_eq!(entry.navigate(B::Cancel, &mut players, true), Action::Songs);
    }

    #[test]
    fn player_navigation_wraps_single_steps_and_pages() {
        let mut entry = score_entry();
        let mut players = new_profiles();
        for n in 1..=12 {
            players.add(n.to_string(), String::new(), true, n);
        }
        players.show_all();
        for (button, id) in [
            (B::Left, 12),
            (B::MoreDown, 10),
            (B::Down, 11),
            (B::MoreUp, 1),
            (B::Right, 2),
            (B::Up, 1),
        ] {
            assert_eq!(entry.navigate(button, &mut players, true), Action::Idle);
            assert_eq!(players.selected_id(), Some(id));
        }
        entry.edit(b"2", false);
        players.apply_filter(&[1, 11]);
        assert_eq!(entry.navigate(B::Cancel, &mut players, true), Action::Idle);
        assert_eq!(players.count(), 12);
        assert_eq!(players.selected_id(), Some(2));
    }

    #[test]
    fn avatar_slots_cover_negative_wrap_and_short_lists() {
        let row = avatars(-1.25, 12);
        assert_eq!(row.count, 7);
        assert_eq!(row.items[0].index, -2);
        assert_eq!(row.items[6].index, 4);
        let single = avatars(0.0, 1);
        assert_eq!(single.count, 1);
        assert_eq!(single.items[0].index, -2);
        assert_eq!(single.items[0].x, -0.115);
        assert_eq!(single.items[0].top, 0.27);
        let pair = avatars(1.0, 2);
        assert_eq!(pair.items[1].x, single.items[0].x);
        assert_eq!(avatars(0.0, 0).count, 0);
    }
}

#[cfg(test)]
mod matching {
    use super::*;

    #[test]
    fn profile_picture_search_prefers_the_selected_theme_and_keeps_saved_names() {
        use crate::assets::{open_installation, types::SystemPaths};
        let root = std::env::temp_dir().join(format!("performous-pictures-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let image = |theme: &str| {
            root.join("themes")
                .join(theme)
                .join("pictures")
                .join("Sam.png")
        };
        for theme in ["custom", "default"] {
            std::fs::create_dir_all(image(theme).parent().unwrap()).unwrap();
            std::fs::write(image(theme), b"").unwrap();
        }
        let search = open_installation(SystemPaths {
            base: root.clone(),
            share: root.clone(),
            ..Default::default()
        })
        .unwrap();
        let mut player = Profile {
            name: "Sam".into(),
            id: 7,
            picture: "Sam.png".into(),
            path: Vec::new(),
        };
        for theme in ["custom", "default"] {
            player.path = player.picture_path(&search, "custom").unwrap();
            assert_eq!(player.path, image(theme).as_os_str().as_encoded_bytes());
            std::fs::remove_file(image(theme)).unwrap();
        }
        assert!(player.picture_path(&search, "custom").unwrap().is_empty());
        assert_eq!(player.picture, "Sam.png");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn search_visits_names_in_id_order_and_preserves_a_matching_selection() {
        let mut players = Profiles::default();
        for (id, name) in [(12, "Ada"), (5, "Ava"), (4, "Kai")] {
            players.add(name.into(), String::new(), true, id);
        }
        players.show_all();
        players.advance(-1);
        let mut visited = Vec::new();
        players.filter_by(|name| {
            visited.push(name.to_owned());
            Ok::<_, ()>(name.starts_with('A'))
        });
        assert_eq!(visited, ["Kai", "Ava", "Ada"]);
        assert_eq!(players.count(), 2);
        assert_eq!(players.current_name(), "Ada");
        assert_eq!(players.selection(), 1);
    }

    #[test]
    fn locale_failure_restores_the_full_list_instead_of_retaining_a_partial_result() {
        let mut players = Profiles::default();
        for id in 1..=4 {
            players.add(id.to_string(), String::new(), true, id);
        }
        players.apply_filter(&[1]);
        players.filter_by(|name| match name {
            "1" => Ok(true),
            "2" => Ok(false),
            "3" => Err(()),
            _ => panic!("stop on conversion error"),
        });
        assert_eq!(players.count(), 4);
        assert_eq!(players.current_name(), "2");
    }
}
