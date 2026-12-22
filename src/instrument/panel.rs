//! Instrument join and pause menus. Navigation and a fret change can both
//! occur on one input, with the navigation taking effect first.
use super::{Artwork, Overlay, Tracks, art::DrawResult, types::*};
use crate::game::ScreenId;
use crate::{
    display::{self, types::Layer},
    textures::types::Layout,
};
use crate::{input::types::DevType, menu, settings::step_option, textures::layout};

pub fn panel() -> Panel {
    Panel {
        nav: menu::state(),
        rows: Vec::with_capacity(5),
        marks: Vec::with_capacity(8),
        width: 0.,
        track: 0,
        difficulty: 0,
        lefty: false,
        rejoin: false,
    }
}

impl Menu {
    fn mark_selection(&self, marks: &mut Vec<Mark>, y: f32, index: usize, count: usize) {
        use MarkKind as K;
        let mut mark = |kind, x, y, key| marks.push(Mark { kind, x, y, key });
        let up = self.up_down && index > 0;
        let down = self.up_down && index + 1 < count;
        mark(K::Left, self.left, y, 0);
        mark(K::Right, self.right, y, 0);
        if up {
            mark(K::Up, self.vertical, y - self.step, 0);
        }
        if down {
            mark(K::Down, self.vertical, y + self.step, 0);
        }
        if self.left_key != 0 {
            mark(K::LeftKey, self.hint_left, y, self.left_key);
            mark(K::RightKey, self.hint_right, y, self.right_key);
            if self.drum_keys && up {
                mark(K::LeftKey, self.hint_left, y - self.step, b'I');
            }
            if self.drum_keys && down {
                mark(K::LeftKey, self.hint_left, y + self.step, b'O');
            }
        }
    }
}

impl Panel {
    fn push(&mut self, item: Item, caption: Caption, enabled: bool) {
        self.rows.push(PanelRow {
            item,
            caption,
            enabled,
            selected: false,
            y: 0.,
            alpha: 1.,
        });
    }

    /// Lay out all labels with last frame's width. The selected label has
    /// up to four arrows followed by their corresponding keyboard hints.
    pub fn arrange(
        &mut self,
        device: DevType,
        keyboard: bool,
        available: f64,
        text_height: f32,
    ) -> Menu {
        let count = self.rows.len();
        let geometry = super::menu(
            device,
            keyboard,
            self.lefty,
            self.width,
            available,
            text_height,
            count,
        );
        self.marks.clear();
        let mut y = geometry.y;
        for (index, row) in self.rows.iter_mut().enumerate() {
            row.y = y;
            row.alpha = if row.enabled { 1. } else { 0.5 };
            row.selected = index == self.nav.selected as usize;
            if row.selected {
                geometry.mark_selection(&mut self.marks, y, index, count);
            }
            // Repeated addition is visible on the final rows.
            y += geometry.step;
        }
        geometry
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut Artwork,
        overlay: &Overlay,
        device: DevType,
        keyboard: bool,
    ) -> DrawResult {
        let view = display::projection(painter.screen_height(), overlay.center(), 0., 0.75);
        painter.transformed(window, Layer::Frustum, &view, |window| {
            self.draw_rows(painter, window, art, overlay, device, keyboard)
        })
    }

    fn draw_rows(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut Artwork,
        overlay: &Overlay,
        device: DevType,
        keyboard: bool,
    ) -> DrawResult {
        if self.rows.is_empty() {
            return Ok(());
        }
        // Each read advances the width animation. Preserve both samples.
        overlay.width();
        let menu = self.arrange(
            device,
            keyboard,
            overlay.width(),
            art.theme.option_selected.size.height,
        );
        let transform = display::scale(menu.scale, menu.scale, menu.scale);
        painter.transformed(window, Layer::Model, &transform, |window| {
            let mut background = layout(0.);
            background.centered(0., 0.).stretch(self.width, menu.height);
            painter.image_at(window, &art.theme.bg, &background)?;
            self.paint(&menu, painter, window, art)
        })
    }

    fn paint(
        &mut self,
        menu: &Menu,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut Artwork,
    ) -> DrawResult {
        let Some(current) = self.rows.get(self.nav.selected as usize) else {
            return Ok(());
        };
        let theme = &mut art.theme;
        let mut widest = 0_f32;
        for row in &self.rows {
            if row.selected {
                // Hints use the normal option cache and full opacity, even
                // for a disabled row. They do not affect next frame's width.
                for mark in &self.marks {
                    let area = mark.area();
                    if mark.key == 0 {
                        let arrow = art
                            .arrows
                            .get(mark.kind as usize)
                            .ok_or("Unknown menu arrow")?;
                        painter.image_at(window, arrow, &area)?;
                    } else {
                        theme.options.draw_option(
                            painter,
                            window,
                            &[mark.key],
                            &area,
                            painter.screen_height(),
                        )?;
                    }
                }
            }
            let mut area = layout(0.);
            area.centered(menu.text, row.y);
            let text = row.caption.name.as_bytes();
            let width = painter.alpha(window, row.alpha, |window| {
                if row.selected {
                    let label = &mut theme.option_selected;
                    label.dimensions = area;
                    label.draw_bytes(painter, window, text)?;
                    Ok(label.size.width)
                } else {
                    theme
                        .options
                        .draw_option(painter, window, text, &area, painter.screen_height())
                }
            })?;
            widest = widest.max(width);
        }
        if !current.caption.comment.is_empty() {
            theme.comment.dimensions.middle(0.).screen_bottom(-0.12);
            theme
                .comment
                .draw_bytes(painter, window, current.caption.comment.as_bytes())?;
        }
        self.measure(menu, widest);
        Ok(())
    }

    pub fn measure(&mut self, layout: &Menu, text_width: f32) {
        self.width = layout.measured_width(text_width);
    }

    fn clear(&mut self) {
        self.rows.clear();
        // Rebuilding a panel preserves whether the player has it open.
        self.nav.reset();
    }

    fn lefty_comment(&self, painter: &Painter, tracks: &Tracks) -> std::io::Result<String> {
        if tracks.device() == DevType::DANCEPAD {
            return Ok(String::new());
        }
        let title = painter.translate("Toggle lefty-mode")?;
        let state = painter.translate(if self.lefty { "ON" } else { "OFF" })?;
        Ok(format!("{title}\n ({state})"))
    }

    pub fn setup_join(
        &mut self,
        painter: &Painter,
        tracks: &Tracks,
        level: i32,
    ) -> std::io::Result<bool> {
        let labels = JoinLabels {
            ready: painter.caption("Ready!", "Start performing!")?,
            track: painter.caption(tracks.current(), "Select track")?,
            level: painter.caption(
                super::level_name(tracks.device(), level),
                "Select difficulty",
            )?,
            lefty: Caption {
                name: painter.translate("Lefty-mode")?,
                comment: self.lefty_comment(painter, tracks)?,
            },
            quit: painter.caption("Quit", "Exit to song browser")?,
        };
        Ok(self.join(tracks, level, labels))
    }

    pub fn refresh_join(
        &mut self,
        painter: &Painter,
        tracks: &Tracks,
        level: i32,
    ) -> std::io::Result<()> {
        self.refresh(
            painter.translate(tracks.current())?,
            painter.translate(super::level_name(tracks.device(), level))?,
            self.lefty_comment(painter, tracks)?,
        );
        Ok(())
    }

    pub fn setup_pause(&mut self, painter: &Painter, report: bool) -> std::io::Result<()> {
        self.pause(
            report,
            PauseLabels {
                resume: painter.caption("Resume", "Back to performing!")?,
                report: painter.caption(
                    "Save for a bug report",
                    "Save this game so that it\ncan be attached to a bug report",
                )?,
                rejoin: painter.caption("Rejoin", "Change selections")?,
                restart: painter.caption("Restart", "Start the song\nfrom the beginning")?,
                quit: painter.caption("Quit", "Exit to song browser")?,
            },
        );
        Ok(())
    }

    pub fn join(&mut self, tracks: &Tracks, level: i32, labels: JoinLabels) -> bool {
        self.clear();
        let levels = tracks.levels();
        if levels.is_empty() {
            return false;
        }
        self.track = tracks.index() as u16;
        self.difficulty = levels.iter().rposition(|&n| n == level).unwrap_or(0) as u16;
        self.push(Item::Close, labels.ready, true);
        if tracks.device() != DevType::DRUMS {
            self.push(Item::Track, labels.track, tracks.entries().len() > 1);
        }
        self.push(Item::Difficulty, labels.level, levels.len() > 1);
        if tracks.device() != DevType::DANCEPAD {
            self.push(Item::Lefty, labels.lefty, true);
        }
        self.push(Item::Quit, labels.quit, true);
        true
    }

    pub fn pause(&mut self, report: bool, labels: PauseLabels) {
        self.clear();
        self.push(Item::Close, labels.resume, true);
        if report {
            self.push(Item::Report, labels.report, true);
        }
        self.push(Item::Rejoin, labels.rejoin, true);
        self.push(Item::Restart, labels.restart, true);
        self.push(Item::Quit, labels.quit, true);
    }

    pub fn refresh(&mut self, track: String, level: String, lefty: String) {
        for row in &mut self.rows {
            match row.item {
                Item::Track => row.caption.name.clone_from(&track),
                Item::Difficulty => row.caption.name.clone_from(&level),
                Item::Lefty => row.caption.comment.clone_from(&lefty),
                _ => {}
            }
        }
    }

    fn activate(&mut self, dir: i32, tracks: &Tracks) -> Response {
        let Some(row) = self.rows.get(self.nav.selected as usize) else {
            return Response::default();
        };
        let mut response = Response::default();
        match row.item {
            Item::Close => self.nav.back(),
            Item::Quit | Item::Restart => {
                response.effect = if row.item == Item::Quit {
                    PanelEffect::Quit
                } else {
                    PanelEffect::Restart
                };
                self.clear();
            }
            Item::Report => {
                response.effect = PanelEffect::Report;
                response.name.clone_from(&row.caption.name);
            }
            item => {
                response.effect = PanelEffect::Changed;
                response.name.clone_from(&row.caption.name);
                match item {
                    Item::Track => {
                        self.track = step_option(self.track, dir, tracks.entries().len())
                    }
                    Item::Difficulty => {
                        self.difficulty = step_option(self.difficulty, dir, tracks.levels().len())
                    }
                    Item::Lefty => self.lefty = !self.lefty,
                    Item::Rejoin => self.rejoin = !self.rejoin,
                    _ => {}
                }
            }
        }
        response
    }

    pub fn apply(&mut self, route: &Route, tracks: &Tracks) -> [Response; 2] {
        let mut effects = [Response::default(), Response::default()];
        match route.action {
            Action::Open => self.nav.open = true,
            Action::Close => self.nav.open = false,
            Action::Previous => self.nav.step(-1, self.rows.len()),
            Action::Next => self.nav.step(1, self.rows.len()),
            Action::Increase => effects[0] = self.activate(1, tracks),
            Action::Decrease => effects[0] = self.activate(-1, tracks),
            _ => {}
        }
        if route.fret_action != 0 {
            effects[1] = self.activate(route.fret_action, tracks);
        }
        effects
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Command {
    Activate(ScreenId),
    Report,
    Adjust,
    Refresh,
}

impl EventBatch {
    /// Navigation can trigger a command before the same input's fret
    /// action. Save the original selection before changing tracks.
    pub(super) fn deliver(&self, mut run: impl FnMut(Command) -> DrawResult) -> DrawResult {
        use crate::logging::{
            self,
            types::{Level, System},
        };
        let debug = |line: String| logging::record(System::LOGGER, Level::Debug, line.as_bytes());
        for response in &self.responses {
            match response.effect {
                PanelEffect::Changed => debug(format!(
                    "Trying to change value for menu option={}",
                    response.name
                )),
                PanelEffect::Report => {
                    debug(format!("Selected menu option={}", response.name));
                    run(Command::Report)?;
                }
                PanelEffect::Restart | PanelEffect::Quit => {
                    let screen = if response.effect == PanelEffect::Restart {
                        ScreenId::Sing
                    } else {
                        ScreenId::Songs
                    };
                    debug(format!("Entering screen={}...", screen.name()));
                    run(Command::Activate(screen))?;
                }
                _ => {}
            }
        }
        run(Command::Adjust)?;
        run(Command::Refresh)
    }
}

impl Mark {
    fn area(&self) -> Layout {
        let mut area = layout(0.);
        match self.kind {
            MarkKind::LeftKey => area.left_at(self.x).center(self.y),
            MarkKind::RightKey => area.right_at(self.x).center(self.y),
            _ => area.stretch(0.05, 0.05).centered(self.x, self.y),
        };
        area
    }
}

#[test]
fn keyboard_hints_are_edge_aligned_while_arrow_textures_are_centered() {
    use crate::textures::types::Anchor;
    let mut mark = Mark {
        kind: MarkKind::LeftKey,
        x: -0.5,
        y: 0.125,
        key: b'I',
    };
    let area = mark.area();
    assert_eq!(
        (area.horizontal, area.x, area.y),
        (Anchor::Start, -0.5, 0.125)
    );
    mark.kind = MarkKind::RightKey;
    mark.x = 0.5;
    let area = mark.area();
    assert_eq!((area.horizontal, area.x, area.y), (Anchor::End, 0.5, 0.125));
    mark.kind = MarkKind::Right;
    mark.key = 0;
    let area = mark.area();
    assert_eq!(
        (area.horizontal, area.width, area.height),
        (Anchor::Center, 0.05, 0.05)
    );
    assert_eq!((area.x, area.y), (0.5, 0.125));
}

#[test]
fn commands_precede_selection_and_refresh() {
    use Command::*;
    let commands = |first, second| {
        let mut batch = EventBatch::done(BatchEnd::Adjust);
        batch.responses[0].effect = first;
        batch.responses[1].effect = second;
        let mut log = Vec::new();
        batch
            .deliver(|command| {
                log.push(command);
                Ok(())
            })
            .unwrap();
        log
    };
    assert_eq!(
        commands(PanelEffect::Report, PanelEffect::Report),
        [Report, Report, Adjust, Refresh]
    );
    assert_eq!(
        commands(PanelEffect::Changed, PanelEffect::Idle),
        [Adjust, Refresh]
    );
    assert_eq!(
        commands(PanelEffect::Restart, PanelEffect::Quit),
        [
            Activate(ScreenId::Sing),
            Activate(ScreenId::Songs),
            Adjust,
            Refresh
        ]
    );
}
