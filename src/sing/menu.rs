//! Vocal setup and the pause menu share a cursor. Changing the mode rebuilds
//! the track selectors at their defaults while leaving the mode selected.
use super::{Stage, types::*, views::LyricGrid, voice_menu, voices};
use crate::charts::{
    parts::{BOTH, LEAD, SECOND, TOGETHER},
    types::VocalParts,
};
use crate::{menu, settings::step_integer};

struct Parts {
    labels: VoiceLabels,
    names: Vec<String>,
    defaults: [u16; 3],
    ensemble: Vec<u16>,
    choices: Vec<u16>,
    duet: bool,
}

// The library sorts by internal ID. Restore chart order for ensembles,
// including multi-digit singer numbers such as P10.
fn ensemble_order(tracks: &VocalParts) -> Vec<u16> {
    let mut order: Vec<_> = (0..tracks.tracks.len() as u16).collect();
    order.sort_by_key(|&index| match tracks.track(index.into()).id.as_str() {
        LEAD => 1,
        SECOND => 2,
        id => id
            .strip_prefix('P')
            .and_then(|n| n.parse().ok())
            .unwrap_or(u32::MAX),
    });
    order
}

// Choices index the original track list. Disambiguate labels without
// merging distinct parts that share a performer name.
fn part_names(tracks: &VocalParts) -> Vec<String> {
    let mut counts = std::collections::HashMap::new();
    for track in &tracks.tracks {
        *counts.entry(&track.name).or_insert(0usize) += 1;
    }
    tracks
        .tracks
        .iter()
        .map(|track| {
            if counts[&track.name] == 1 {
                return track.name.clone();
            }
            let part = match track.id.as_str() {
                LEAD => "P1",
                SECOND => "P2",
                id => id,
            };
            format!("{} ({part})", track.name)
        })
        .collect()
}

impl Parts {
    fn new(players: usize, tracks: &VocalParts, labels: VoiceLabels, karaoke: bool) -> Self {
        let together = tracks.index_of(TOGETHER);
        let ensemble = if karaoke
            && tracks.tracks.len() >= 3
            && together.is_none()
            && tracks.index_of(BOTH).is_none()
        {
            ensemble_order(tracks)
        } else {
            Vec::new()
        };
        let defaults = if let Some(together) = together {
            // XML singer IDs are chart-defined.
            let mut solo = (0..tracks.tracks.len()).filter(|&i| i != together);
            let first = solo.next().unwrap_or_default();
            let second = solo.next().unwrap_or(first);
            [first as u16, second as u16, together as u16]
        } else {
            [LEAD, SECOND, BOTH].map(|id| tracks.resolve(id) as u16)
        };
        let slots = if ensemble.is_empty() {
            players.max(1)
        } else {
            players
        };
        Self {
            labels,
            names: part_names(tracks),
            defaults,
            choices: vec![0; slots],
            ensemble,
            duet: true,
        }
    }

    fn show_ensemble(&self) -> bool {
        self.duet && !self.ensemble.is_empty()
    }

    // With fewer microphones than parts, navigate the fixed grid and move
    // mics between parts. Otherwise keep the original per-microphone controls.
    fn by_part(&self) -> bool {
        self.duet && !self.choices.is_empty() && self.choices.len() < self.ensemble.len()
    }

    fn slots(&self) -> &[u16] {
        if self.by_part() {
            &self.ensemble
        } else if self.duet {
            &self.choices
        } else {
            &self.choices[..1]
        }
    }

    fn rebuild(&mut self, rows: &mut Vec<StageRow>) {
        rows.clear();
        let options = voice_menu(self.choices.len(), self.names.len(), self.duet);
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
        if self.show_ensemble() {
            for (choice, &part) in self.choices.iter_mut().zip(self.ensemble.iter().cycle()) {
                *choice = part;
            }
        } else {
            let [lead, second, together] = self.defaults;
            for (choice, default) in self.choices.iter_mut().zip(options.defaults) {
                *choice = match default {
                    Voice::Lead => lead,
                    Voice::Second => second,
                    Voice::Together => together,
                    Voice::Default => 0,
                };
            }
        }
        let help = if self.by_part() {
            crate::settings::translate("Change microphone")
        } else {
            self.labels.track_help.clone()
        };
        for (player, &index) in self.slots().iter().enumerate() {
            rows.push(StageRow {
                action: MenuAction::Track,
                player,
                caption: MenuCaption {
                    name: self
                        .names
                        .get(usize::from(index))
                        .cloned()
                        .unwrap_or_default(),
                    comment: help.clone(),
                },
            });
        }
        rows.push(row(self.labels.quit.clone(), MenuAction::Leave));
    }

    fn change(&mut self, item: &mut StageRow, direction: i32) {
        if self.by_part() {
            let part = self.ensemble[item.player];
            let count = self.choices.len();
            let current = self.choices.iter().position(|&choice| choice == part);
            // Enter an empty slot from either end of the microphone list.
            let next = match (current, direction < 0) {
                (None, false) => 0,
                (None, true) => count - 1,
                (Some(i), false) => (i + 1) % count,
                (Some(i), true) => (i + count - 1) % count,
            };
            if let Some(previous) = current {
                self.choices.swap(previous, next);
            } else {
                self.choices[next] = part;
            }
            return;
        }
        let selection = &mut self.choices[item.player];
        let last = self.names.len().saturating_sub(1) as i32;
        // Walk the same order the user sees, even when P10 sorts before P3.
        if let Some(position) = self.ensemble.iter().position(|part| part == selection) {
            let next = step_integer(position as i32, direction, 1, 0, last);
            *selection = self.ensemble[next as usize];
        } else {
            *selection = step_integer(i32::from(*selection), direction, 1, 0, last) as u16;
        }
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
        self.choose_parts_for_mode(players, tracks, labels, false)
    }

    pub(super) fn choose_parts_for_mode(
        &mut self,
        players: usize,
        tracks: &VocalParts,
        labels: VoiceLabels,
        karaoke: bool,
    ) -> bool {
        let mut parts = Parts::new(players, tracks, labels, karaoke);
        let start = parts.names.len() <= 1;
        self.menu.nav = menu::state();
        parts.rebuild(&mut self.menu.rows);
        self.menu.parts = Some(parts);
        start
    }

    fn selected_parts(&self) -> Voices {
        let Some(parts) = &self.menu.parts else {
            return Voices::default();
        };
        if !parts.show_ensemble() {
            return voices(&parts.choices, parts.duet, parts.names.len());
        }
        // Display order is independent of the number of microphones.
        Voices {
            selected: parts.choices.clone(),
            visible: parts.ensemble.clone(),
            combined: true,
            ..Default::default()
        }
    }

    pub(crate) fn start_parts(&mut self, tracks: &VocalParts) -> Voices {
        let voices = self.selected_parts();
        if voices.combined && tracks.index_of(BOTH).is_none() {
            // Ensembles have no combined track, and SingStar's combined
            // melody drops overlaps. Use the union for skips and grading.
            let mut notes: Vec<_> = voices
                .visible
                .iter()
                .flat_map(|&i| &tracks.track(usize::from(i)).line.notes)
                .map(|n| Span {
                    begin: n.begin,
                    end: n.end,
                })
                .collect();
            notes.sort_by(|a, b| a.begin.total_cmp(&b.begin));
            notes.dedup_by(|next, previous| {
                if next.begin > previous.end {
                    return false;
                }
                previous.end = previous.end.max(next.end);
                true
            });
            self.set_notes(notes);
        } else if let Some(&first) = voices.selected.first() {
            let timing = if voices.combined {
                tracks.named(BOTH)
            } else {
                tracks.track(usize::from(first))
            };
            self.set_voice(&timing.line.notes);
        }
        voices
    }

    pub(crate) fn pause_options(&mut self, skip: bool, labels: PauseLabels) {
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
        self.menu.nav.open = true;
    }

    pub(crate) fn paint_menu(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        inputs: &Inputs,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let cursor = self.cursor();
        let Some(current) = self.menu.rows.get(cursor) else {
            return Ok(());
        };
        // The pause menu reuses the same cursor and retains the song's parts.
        if self.menu.rows[0].action == MenuAction::Begin
            && let Some(parts) = &self.menu.parts
            && parts.show_ensemble()
        {
            let height = painter.screen_height();
            let grid = LyricGrid::new(parts.ensemble.len(), height);
            let mut display =
                self.visuals
                    .popup
                    .grid(painter, window, self.visuals.player.as_ref())?;
            // Use the song's row and column order, but pack the popup around
            // the widest caption and one mic icon instead of a whole phrase.
            let mut widest = 0_f32;
            for name in &parts.names {
                widest = widest.max(display.option_width(name)?);
            }
            let columns = grid.columns as f32;
            let rows = parts.ensemble.len().div_ceil(grid.columns) as f32;
            let mode = if parts.choices.len() > 1 { 0.65 } else { 0. };
            let step = ((height - 0.16) / (rows + 2. + mode)).min(0.046);
            let cell = (widest + 1.65 * step).min(0.9 / columns);
            let icon = (step * 0.76).min(cell * 0.22);
            let width = (columns * cell + 0.04).max(0.25);
            let panel_height = (rows + 2. + mode) * step;
            let edge = (panel_height - step) * 0.5;
            let controls = (width - 0.03, step * 0.63);
            display.grid_backdrop(width, panel_height)?;
            for (index, row) in self.menu.rows.iter().enumerate() {
                let y = match row.action {
                    MenuAction::Begin => -edge,
                    MenuAction::Mode => -edge + mode * step,
                    MenuAction::Leave => edge,
                    _ => continue,
                };
                display.grid_label(&row.caption.name, index == cursor, (0., y), controls, &[])?;
            }
            let mut icons = Vec::with_capacity(parts.choices.len());
            let focused = parts.slots().get(current.player);
            for (index, &part) in parts.ensemble.iter().enumerate() {
                icons.clear();
                for (player, &choice) in parts.choices.iter().enumerate() {
                    if choice == part && player < inputs.count() {
                        icons.push((
                            crate::playback::mic_color(inputs.name(player)),
                            parts.by_part() || current.player == player,
                        ));
                    }
                }
                let (x, y) = grid.center_in(index, cell, step);
                display.grid_label(
                    &parts.names[usize::from(part)],
                    focused == Some(&part),
                    (x, y + 0.5 * mode * step),
                    (cell - 2. * icon, icon),
                    &icons,
                )?;
            }
            return display.grid_hint(
                &current.caption.comment,
                panel_height * 0.5 + 0.04,
                controls.1,
            );
        }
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
    pub(crate) fn menu_open(&self) -> bool {
        self.menu.nav.open
    }
    pub(crate) fn set_menu(&mut self, open: bool) {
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

    pub(super) fn activate(&mut self, decrease: bool) -> MenuAction {
        use crate::logging::{
            self,
            types::{Level, System},
        };
        let cursor = self.cursor();
        let Some(item) = self.menu.rows.get_mut(cursor) else {
            return MenuAction::Idle;
        };
        // Changing tracks can rebuild the menu and replace the caption.
        let debug = |line: String| logging::record(System::Logger, Level::Debug, line.as_bytes());
        match item.action {
            MenuAction::Mode | MenuAction::Track => debug(format!(
                "Trying to change value for menu option={}",
                item.caption.name
            )),
            MenuAction::Begin | MenuAction::Abort | MenuAction::Quit => {
                debug(format!("Selected menu option={}", item.caption.name))
            }
            _ => {}
        }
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
    fn scored_singing_keeps_two_default_staves_on_larger_charts() {
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        for id in [LEAD, SECOND, "P3"] {
            tracks.insert(vocal_part(id, id));
        }
        stage.choose_parts(3, &tracks, VoiceLabels::default());
        let voices = stage.start_parts(&tracks);
        assert_eq!(
            voices.visible,
            [LEAD, SECOND].map(|id| tracks.find(id) as u16)
        );
    }

    #[test]
    fn karaoke_uses_every_part_in_chart_order_even_without_mics() {
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        let ids = [LEAD, SECOND, "P3", "P10"];
        for (i, id) in ids.iter().enumerate() {
            let mut part = vocal_part(id, id);
            part.line.notes.push(crate::charts::types::SungNote {
                end: i as f64 + 1.,
                ..Default::default()
            });
            tracks.insert(part);
        }
        let order = ids.map(|id| tracks.find(id) as u16);
        for mics in [0, 1, 2, 4] {
            let bypass = stage.choose_parts_for_mode(mics, &tracks, VoiceLabels::default(), true);
            assert!(!bypass);
            let voices = stage.start_parts(&tracks);
            assert_eq!(voices.selected, order[..mics]);
            assert_eq!(voices.visible, order);
            assert_eq!(stage.phase(3.5, false), Phase::Normal);
            assert_eq!(stage.phase(4.5, false), Phase::Finished);
        }
    }

    #[test]
    fn two_mics_can_reach_all_eight_karaoke_parts_without_reordering_them() {
        use crate::input::types::NavButton;
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        let ids = [LEAD, SECOND, "P3", "P4", "P5", "P6", "P7", "P8"];
        for id in ids {
            tracks.insert(vocal_part(id, id));
        }
        let order = ids.map(|id| tracks.find(id) as u16);
        stage.choose_parts_for_mode(2, &tracks, VoiceLabels::default(), true);
        let menu = Playback {
            menu: true,
            paused: true,
            ..Default::default()
        };
        stage.navigation(menu, NavButton::Down, false);
        for id in ids {
            stage.navigation(menu, NavButton::Down, false);
            let current = &stage.rows()[stage.cursor()];
            assert_eq!(current.action, MenuAction::Track);
            assert_eq!(current.caption.name, id);
        }
        assert_eq!(
            stage.navigation(menu, NavButton::Right, false),
            Command::Select
        );
        stage.activate(false);
        assert_eq!(stage.selected_parts().selected, [order[7], order[1]]);
        assert_eq!(
            stage.navigation(menu, NavButton::Left, false),
            Command::Decrease
        );
        stage.activate(true);
        let voices = stage.start_parts(&tracks);
        assert_eq!(voices.selected, [order[1], order[7]]);
        assert_eq!(voices.visible, order);
        assert_eq!(stage.rows()[stage.cursor()].caption.name, "P8");
        stage.navigation(menu, NavButton::Up, false);
        stage.activate(true);
        assert_eq!(stage.selected_parts().selected, [order[1], order[6]]);
        stage.navigation(menu, NavButton::Down, false);
        stage.navigation(menu, NavButton::Down, false);
        assert_eq!(stage.rows()[stage.cursor()].action, MenuAction::Leave);
        stage.choose_parts_for_mode(0, &tracks, VoiceLabels::default(), true);
        stage.move_menu(Command::Next);
        assert_eq!(stage.rows()[stage.cursor()].action, MenuAction::Leave);
        assert_eq!(stage.selected_parts().visible, order);
    }

    #[test]
    fn extra_mics_can_still_share_a_part_and_cycle_in_chart_order() {
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        let ids = [LEAD, SECOND, "P3", "P10"];
        for id in ids {
            tracks.insert(vocal_part(id, id));
        }
        let order = ids.map(|id| tracks.find(id) as u16);
        stage.choose_parts_for_mode(5, &tracks, VoiceLabels::default(), true);
        stage.move_menu(Command::Next);
        stage.move_menu(Command::Next);
        for &part in &order[1..] {
            stage.activate(false);
            let voices = stage.selected_parts();
            assert_eq!(
                voices.selected,
                [part, order[1], order[2], order[3], order[0]]
            );
            assert_eq!(voices.visible, order);
        }
    }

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
    fn xml_duets_default_to_distinct_parts_and_wait_for_both_singers() {
        let mut stage = stage();
        let mut tracks = vocal_parts(0);
        for (id, name, end) in [
            ("P1", "Alice", 2.),
            ("P2", "Bob", 6.),
            ("Together", "Alice & Bob", 2.),
        ] {
            let mut part = vocal_part(id, name);
            part.line.notes.push(crate::charts::types::SungNote {
                end,
                ..Default::default()
            });
            tracks.insert(part);
        }
        stage.choose_parts(
            2,
            &tracks,
            VoiceLabels {
                duet: "Duet".into(),
                normal: "Normal".into(),
                ..Default::default()
            },
        );
        assert_eq!(stage.start_parts(&tracks).selected, [0, 1]);
        assert_eq!(stage.phase(4., false), Phase::Normal);
        assert_eq!(stage.phase(7., false), Phase::Finished);
        stage.move_menu(Command::Next);
        stage.activate(false);
        assert_eq!(stage.start_parts(&tracks).selected, [2, 2]);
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
    fn matching_ultrastar_singer_names_keep_both_lyrics_selectable() {
        let mut chart = crate::library::empty_chart(0);
        let text = "#TITLE:T\n#ARTIST:A\n#P1:Alex\n#P2:Alex\n#BPM:120\nP 1\n: 0 4 3 hey\nP 2\n: 8 4 4 hi\nE\n";
        chart.read_txt_header(text, b".", &mut 0, false).unwrap();
        chart.finish_header();
        let meta = chart.read_txt_header(text, b".", &mut 0, false).unwrap();
        let lyrics = chart.read_txt_notes(text, &meta, &mut 0).unwrap();
        chart.install_lyrics(lyrics, &mut Vec::new()).unwrap();

        let mut stage = stage();
        let tracks = &chart.vocals;
        stage.choose_parts(2, tracks, VoiceLabels::default());
        let first = tracks.find(LEAD) as u16;
        let second = tracks.find(SECOND) as u16;
        assert_eq!(stage.selected_parts().selected, [first, second]);
        assert_eq!(stage.rows()[2].caption.name, "Alex (P1)");
        assert_eq!(stage.rows()[3].caption.name, "Alex (P2)");
        stage.move_menu(Command::Next);
        stage.move_menu(Command::Next);
        stage.activate(true);
        assert_eq!(stage.selected_parts().selected, [second, second]);
        stage.activate(false);
        assert_eq!(stage.selected_parts().selected, [first, second]);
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
        assert_eq!(stage.selected_parts().selected, [tracks.find(LEAD) as u16]);
        stage.reset();
        assert!(stage.choose_parts(1, &vocal_parts(0), VoiceLabels::default()));
        assert!(stage.selected_parts().selected.is_empty());
    }

    #[test]
    fn pause_rows_clear_on_screen_commands_and_resume_closes_without_resetting() {
        let mut stage = stage();
        for skip in [false, true] {
            stage.pause_options(skip, PauseLabels::default());
            assert!(stage.menu_open());
            assert_eq!(stage.rows().len(), 4 + usize::from(skip));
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
