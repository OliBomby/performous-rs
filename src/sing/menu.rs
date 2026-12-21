//! Vocal setup and the pause menu share a cursor. Changing the mode rebuilds
//! the track selectors at their defaults while leaving the mode selected.
use super::{Stage, types::*, voice_menu, voices};
use crate::charts::{
    parts::{BOTH, LEAD, SECOND},
    types::VocalParts,
};
use crate::{menu, settings::step_integer};

struct Parts {
    labels: VoiceLabels,
    names: Vec<String>,
    track_count: usize,
    defaults: [u16; 3],
    choices: Vec<u16>,
    duet: bool,
}

impl Parts {
    fn new(players: usize, tracks: &VocalParts, labels: VoiceLabels) -> Self {
        let track_count = tracks.tracks.len();
        // ConfigItem::addEnum retained the first instance of a display name.
        let mut unique = Vec::new();
        for track in &tracks.tracks {
            if !unique.contains(&track.name) {
                unique.push(track.name.clone());
            }
        }
        let defaults = [LEAD, SECOND, BOTH].map(|id| {
            let name = &tracks.named(id).name;
            unique.iter().position(|v| v == name).unwrap_or_default() as u16
        });
        Self {
            labels,
            names: unique,
            track_count,
            defaults,
            choices: vec![0; players.max(1)],
            duet: true,
        }
    }

    fn rebuild(&mut self, rows: &mut Vec<StageRow>) {
        rows.clear();
        let options = voice_menu(self.choices.len(), self.track_count, self.duet);
        rows.push(row(self.labels.start.clone(), MenuAction::Begin));
        if options.choose_mode {
            let mode = if self.duet {
                &self.labels.duet
            } else {
                &self.labels.normal
            };
            rows.push(row(
                MenuCaption {
                    name: mode.clone(),
                    comment: self.labels.mode_help.clone(),
                },
                MenuAction::Mode,
            ));
        }
        for (player, default) in options.defaults.into_iter().enumerate() {
            let index = match default {
                Voice::Lead => self.defaults[0],
                Voice::Second => self.defaults[1],
                Voice::Together => self.defaults[2],
                _ => 0,
            };
            self.choices[player] = index;
            rows.push(StageRow {
                action: MenuAction::Track,
                player,
                caption: MenuCaption {
                    name: self
                        .names
                        .get(usize::from(index))
                        .cloned()
                        .unwrap_or_default(),
                    comment: self.labels.track_help.clone(),
                },
            });
        }
        rows.push(row(self.labels.quit.clone(), MenuAction::Leave));
    }

    fn change(&mut self, item: &mut StageRow, direction: i32) {
        let selection = &mut self.choices[item.player];
        let last = self.names.len().saturating_sub(1) as u16;
        *selection = step_integer(i32::from(*selection), direction, 1, 0, i32::from(last)) as u16;
        if let Some(name) = self.names.get(usize::from(*selection)) {
            item.caption.name.clone_from(name);
        }
    }
}

fn row(caption: MenuCaption, action: MenuAction) -> StageRow {
    StageRow {
        caption,
        action,
        player: usize::MAX,
    }
}

pub(super) struct StageMenu {
    nav: menu::types::State,
    rows: Vec<StageRow>,
    parts: Option<Parts>,
}

impl Default for StageMenu {
    fn default() -> Self {
        Self {
            nav: menu::state(),
            rows: Vec::new(),
            parts: None,
        }
    }
}

impl Stage {
    /// Returns true for songs which can bypass the selector.
    pub fn choose_parts(
        &mut self,
        players: usize,
        tracks: &VocalParts,
        labels: VoiceLabels,
    ) -> bool {
        let mut parts = Parts::new(players, tracks, labels);
        let start = parts.track_count <= 1;
        self.menu.nav = menu::state();
        parts.rebuild(&mut self.menu.rows);
        self.menu.parts = Some(parts);
        start
    }

    fn selected_parts(&self) -> Voices {
        self.menu
            .parts
            .as_ref()
            .map_or_else(Voices::default, |parts| {
                voices(&parts.choices, parts.duet, parts.track_count)
            })
    }

    pub fn start_parts(&mut self, tracks: &VocalParts) -> Voices {
        let voices = self.selected_parts();
        // One timing track drives the skip prompt and grading, even when
        // several singers use separate lyric layouts.
        if let Some(&first) = voices.selected.first() {
            let timing = if voices.combined {
                tracks.named(BOTH)
            } else {
                tracks
                    .tracks
                    .get(usize::from(first))
                    .unwrap_or(&tracks.fallback)
            };
            self.set_voice(&timing.line.notes);
        }
        voices
    }

    pub fn pause_options(&mut self, skip: bool, labels: PauseLabels) {
        let items = &mut self.menu.rows;
        items.clear();
        items.push(row(labels.resume, MenuAction::Resume));
        items.push(row(labels.restart, MenuAction::Restart));
        if skip {
            items.push(row(labels.skip, MenuAction::Skip));
        }
        items.push(row(labels.abort, MenuAction::Abort));
        items.push(row(labels.quit, MenuAction::Quit));
        self.menu.nav.reset();
        self.menu.nav.open = false;
    }

    pub fn paint_menu(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        inputs: &Inputs,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let cursor = self.cursor();
        let Some(current) = self.menu.rows.get(cursor) else {
            return Ok(());
        };
        let rows = self.menu.rows.iter().map(|row| {
            let color = (row.player < inputs.count())
                .then(|| crate::playback::mic_color(inputs.name(row.player)));
            (row.caption.name.as_str(), color)
        });
        self.visuals.popup.draw(
            painter,
            window,
            self.visuals.player.as_ref(),
            rows,
            cursor,
            (&current.caption.comment, -0.08),
        )
    }

    pub fn rows(&self) -> &[StageRow] {
        &self.menu.rows
    }
    pub fn cursor(&self) -> usize {
        self.menu.nav.selected as usize
    }
    pub fn menu_open(&self) -> bool {
        self.menu.nav.open
    }
    pub fn set_menu(&mut self, open: bool) {
        self.menu.nav.open = open;
    }

    pub(super) fn move_menu(&mut self, command: Command) {
        let count = self.menu.rows.len();
        match command {
            Command::Last => self.menu.nav.last(count),
            Command::Next => self.menu.nav.step(1, count),
            Command::Previous => self.menu.nav.step(-1, count),
            _ => {}
        }
    }

    pub(super) fn adjustable(&self) -> bool {
        self.rows()
            .get(self.cursor())
            .is_some_and(|item| matches!(item.action, MenuAction::Mode | MenuAction::Track))
    }

    pub fn activate_menu(&mut self, decrease: bool) -> Transition {
        use crate::logging::{
            self,
            types::{Level, System},
        };
        let debug = |line: String| logging::record(System::LOGGER, Level::Debug, line.as_bytes());
        // Capture the original caption before changing a track rebuilds the menu.
        if let Some(row) = self.rows().get(self.cursor()) {
            match row.action {
                MenuAction::Mode | MenuAction::Track => debug(format!(
                    "Trying to change value for menu option={}",
                    row.caption.name
                )),
                MenuAction::Begin | MenuAction::Abort | MenuAction::Quit => {
                    debug(format!("Selected menu option={}", row.caption.name))
                }
                _ => {}
            }
        }
        let action = self.activate(decrease);
        let screen = match action {
            MenuAction::Restart => "Sing",
            MenuAction::Skip => "Playlist",
            MenuAction::Leave | MenuAction::Abort | MenuAction::Quit => "Songs",
            _ => "",
        };
        if matches!(
            action,
            MenuAction::Restart | MenuAction::Skip | MenuAction::Leave
        ) {
            debug(format!("Entering screen={screen}..."));
        }
        Transition {
            begin: action == MenuAction::Begin,
            broken: action == MenuAction::Abort,
            screen: screen.into(),
        }
    }

    fn activate(&mut self, decrease: bool) -> MenuAction {
        let cursor = self.cursor();
        let Some(item) = self.menu.rows.get_mut(cursor) else {
            return MenuAction::Idle;
        };
        let action = item.action;
        match action {
            MenuAction::Mode => {
                if let Some(parts) = &mut self.menu.parts {
                    parts.duet = decrease || parts.labels.duet == parts.labels.normal;
                    parts.rebuild(&mut self.menu.rows);
                }
            }
            MenuAction::Track => {
                if let Some(parts) = &mut self.menu.parts {
                    parts.change(item, if decrease { -1 } else { 1 });
                }
            }
            MenuAction::Resume => self.menu.nav.back(),
            MenuAction::Leave | MenuAction::Restart | MenuAction::Skip => {
                self.menu.nav.reset();
                self.menu.rows.clear();
            }
            _ => {}
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::{vocal_part, vocal_parts};
    use crate::sing::stage;

    #[test]
    fn song_phase_follows_the_combined_part_only_for_separate_visible_tracks() {
        use crate::charts::types::SungNote;
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        for (id, end) in [(BOTH, 10.), (LEAD, 2.), (SECOND, 6.)] {
            let mut voice = vocal_part(id, id);
            voice.line.notes.push(SungNote {
                end,
                ..Default::default()
            });
            tracks.insert(voice);
        }
        let labels = VoiceLabels {
            duet: "Duet".into(),
            normal: "Normal".into(),
            ..Default::default()
        };
        stage.choose_parts(2, &tracks, labels);
        let duet = stage.start_parts(&tracks);
        assert!(duet.combined);
        assert_eq!(stage.phase(8., false), Phase::Normal);
        assert_eq!(stage.phase(11., false), Phase::Finished);
        stage.reset();
        stage.choose_parts(1, &tracks, VoiceLabels::default());
        let solo = stage.start_parts(&tracks);
        assert!(!solo.combined);
        assert_eq!(stage.phase(2., false), Phase::Normal);
        assert_eq!(stage.phase(3., false), Phase::Finished);
        stage.reset();
        let none = vocal_parts(0);
        stage.choose_parts(0, &none, VoiceLabels::default());
        assert!(stage.start_parts(&none).visible.is_empty());
        assert_eq!(stage.phase(12., false), Phase::Normal);
    }

    #[test]
    fn pause_selection_preserves_the_destination_and_broken_flag() {
        for (index, screen, broken) in [
            (0, "", false),
            (1, "Sing", false),
            (2, "Playlist", false),
            (3, "Songs", true),
            (4, "Songs", false),
        ] {
            let mut stage = stage();
            stage.pause_options(true, PauseLabels::default());
            stage.set_menu(true);
            for _ in 0..index {
                stage.move_menu(Command::Next);
            }
            let next = stage.activate_menu(false);
            assert_eq!(next.screen, screen);
            assert_eq!(next.broken, broken);
            assert!(!next.begin);
        }
    }

    #[test]
    fn changing_mode_rebuilds_defaults_and_honors_track_limits() {
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        tracks.insert(vocal_part(BOTH, "Both"));
        tracks.insert(vocal_part(SECOND, "Moon"));
        tracks.insert(vocal_part(LEAD, "Sun"));
        let labels = VoiceLabels {
            duet: "Duet".into(),
            normal: "Normal".into(),
            ..Default::default()
        };
        assert!(!stage.choose_parts(3, &tracks, labels));
        assert_eq!(stage.selected_parts().selected, [2, 1, 2]);
        assert_eq!(stage.rows()[4].player, 2);
        stage.move_menu(Command::Next);
        assert!(stage.adjustable());
        assert_eq!(stage.activate(false), MenuAction::Mode);
        assert_eq!(stage.cursor(), 1);
        assert_eq!(stage.rows().len(), 4);
        assert_eq!(stage.rows()[1].caption.name, "Normal");
        stage.move_menu(Command::Next);
        stage.activate(true);
        assert_eq!(stage.selected_parts().selected, [0, 0, 0]);
        stage.activate(false);
        assert_eq!(stage.selected_parts().selected, [1, 1, 1]);
        stage.move_menu(Command::Previous);
        stage.activate(true);
        assert_eq!(stage.selected_parts().selected, [2, 1, 2]);
        stage.move_menu(Command::Next);
        stage.activate(false);
        assert_eq!(stage.rows()[2].caption.name, "Sun");
        stage.activate(true);
        assert_eq!(stage.selected_parts().visible, [1, 2]);
        stage.move_menu(Command::Last);
        assert_eq!(stage.activate(false), MenuAction::Leave);
        assert_eq!(stage.activate(false), MenuAction::Idle);
    }

    #[test]
    fn no_mic_duets_and_duplicate_display_names_keep_the_original_indices() {
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        tracks.insert(vocal_part(BOTH, "Both"));
        tracks.insert(vocal_part(SECOND, "Moon"));
        tracks.insert(vocal_part(LEAD, "Sun"));
        tracks.insert(vocal_part("Extra", "Moon"));
        assert!(!stage.choose_parts(0, &tracks, VoiceLabels::default()));
        assert_eq!(stage.rows().len(), 3);
        assert_eq!(stage.selected_parts().selected, [2]);
        stage.reset();
        assert!(stage.choose_parts(1, &vocal_parts(0), VoiceLabels::default()));
        assert!(stage.selected_parts().selected.is_empty());
    }

    #[test]
    fn pause_rows_clear_on_screen_commands_and_resume_closes_without_resetting() {
        let mut stage = stage();
        for skip in [false, true] {
            stage.pause_options(skip, PauseLabels::default());
            assert!(!stage.menu_open());
            assert_eq!(stage.rows().len(), 4 + usize::from(skip));
            stage.set_menu(true);
            assert_eq!(stage.activate(false), MenuAction::Resume);
            assert!(!stage.menu_open());
            stage.set_menu(true);
            stage.move_menu(Command::Last);
            assert_eq!(stage.activate(false), MenuAction::Quit);
            stage.move_menu(Command::Previous);
            assert_eq!(stage.activate(false), MenuAction::Abort);
            stage.move_menu(Command::Previous);
            assert_eq!(
                stage.activate(false),
                if skip {
                    MenuAction::Skip
                } else {
                    MenuAction::Restart
                }
            );
            assert!(stage.rows().is_empty());
        }
    }
}
