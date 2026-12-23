//! One live dancer. Resolve stops separately for each input and the frame.
use super::types::{
    DanceTracks, DrawState, Feedback, Frame, Layout, Painter, Scene, Step, Viewport,
};
use super::{Dance, View, new_view, player};
use crate::input::types::Claim;
use crate::instrument::{
    InputClock, Tracks, displayed_score,
    types::{BatchEnd, Counter, Dispatch, EventBatch, Panel, Participation},
};
use crate::recording::{Recorder, recorder};
use crate::{
    display::{self, types::Layer},
    instrument::Artwork,
};

pub struct Session {
    game: Box<Dance>,
    view: Box<View>,
    pub(super) scene: Scene,
    pub(super) cursor: f32,
    recorder: Recorder,
    counters: [Counter; 2],
    level: u32,
    time: f64,
    clock: InputClock,
    penalty: bool,
}

pub fn session(tracks: &DanceTracks) -> Box<Session> {
    Box::new(Session {
        game: player(tracks),
        view: new_view(),
        scene: Scene::default(),
        cursor: 0.,
        recorder: recorder(),
        counters: Default::default(),
        level: 0,
        time: 0.,
        clock: InputClock::default(),
        penalty: false,
    })
}

impl Session {
    pub fn select_steps(&mut self, track: &str, level: u32, steps: Vec<Step>) {
        self.game.set_steps(steps);
        self.view.reset_hits(self.game.steps().len());
        self.level = level;
        self.recorder.chart(track, level);
    }

    pub fn level(&self) -> u32 {
        self.level
    }

    pub fn notes_begin(&self) -> f64 {
        // Steps are ordered by end time. The first suffix minimum covers the entire chart.
        self.game.earliest.first().copied().unwrap_or(f64::INFINITY)
    }

    pub fn game(&self) -> &Dance {
        &self.game
    }

    pub fn report(&self) -> &Recorder {
        &self.recorder
    }

    pub fn start_frame(
        &mut self,
        song_time: f64,
        penalty: bool,
        participant: &mut Participation,
    ) -> Frame {
        self.clock = InputClock::new(song_time);
        self.recorder.frame(song_time);
        self.penalty = penalty;
        let frame = self.game.queued_frame(song_time);
        self.time = frame.time;
        for _ in 0..frame.passed {
            participant.note_passed(self.time);
        }
        frame
    }

    pub fn events(
        &mut self,
        device: &mut Claim,
        player: &mut Participation,
        menu: &mut Panel,
        tracks: &Tracks,
    ) -> EventBatch {
        while let Some((route, value, time)) = player.next_input(device, menu, &self.clock) {
            if let Some(adjust) = menu.process_menu(&route, tracks) {
                return adjust;
            }
            if route.dispatch == Dispatch::Play {
                self.press_at(time, route.button, route.panel, value);
            }
        }
        EventBatch::done(BatchEnd::Drained)
    }

    pub fn press(&mut self, button: u32, panel: u32, value: f64) {
        self.press_at(self.clock.song, button, panel, value);
    }

    fn press_at(&mut self, song_time: f64, button: u32, panel: u32, value: f64) {
        let time = self.game.chart_time(song_time);
        self.recorder.input_at(song_time, button, value, 0.);
        self.game.input(time, panel, value != 0., self.penalty);
        self.view.light(panel, value != 0.);
    }

    pub fn end_frame(&mut self, changed: bool, participant: &mut Participation) -> i32 {
        let streak = self.game.update(self.time, self.penalty);
        if changed {
            participant.active();
        }
        let score = self.game.score();
        self.recorder
            .state(score.points, score.streak, score.longest, 0.);
        streak
    }

    pub fn rejoin(&mut self) {
        self.game.reset_score();
        self.recorder.rejoin();
    }

    pub(crate) fn counters(&mut self, width: f32) -> &[Counter] {
        let state = self.game.score();
        let value = self.displayed_score();
        let [score, streak] = &mut self.counters;
        let x = 0.32 * width;
        score.set(format_args!("{value}"), x, -0.35, 0., [1.; 4]);
        streak.set(
            format_args!("{}/{}", state.streak as u32, state.longest as u32),
            x,
            -0.32,
            0.,
            [1.; 4],
        );
        &self.counters
    }

    pub fn displayed_score(&self) -> u32 {
        let points = self.game.score().points;
        // Multiplying by the rounded factor can truncate a perfect run to 9,999.
        if points > 0. && points == self.game.max_points {
            return 10_000;
        }
        displayed_score(points, self.game.factor())
    }

    pub fn prepare_track(
        &mut self,
        song_time: f64,
        layout: &Layout,
        beats: &[f64],
        overlay: &crate::instrument::Overlay,
        height: f32,
    ) -> Viewport {
        self.view
            .prepare(&self.game, song_time, layout, beats, &mut self.scene);
        self.cursor = layout.cursor;
        viewport(overlay.center(), overlay.width() as f32, height)
    }
}

fn viewport(center: f32, width: f32, height: f32) -> Viewport {
    // Keep the original edge rounding and space for eight pads.
    let mut area = crate::textures::layout(1.);
    area.screen_top(0.).middle(center).stretch(width, 1.);
    Viewport {
        center: 0.5 * (area.left() + area.right_edge()),
        width: area.width,
        transform: crate::display::positioned(0., area.top(height), 0., area.width / 8.),
    }
}

#[test]
fn the_pad_viewport_preserves_the_original_edge_rounding() {
    let area = viewport(0.1, 0.65, 0.5625);
    assert_eq!(area.center, 0.1_f32.next_down());
    assert_eq!(area.width, 0.65);
    assert_eq!(
        area.transform.values,
        crate::display::positioned(0., -0.28125, 0., 0.65 / 8.).values
    );
}

#[test]
fn closing_the_dance_menu_yields_to_selection_before_the_next_release() {
    use crate::{
        input::{queue, types::*},
        instrument::{panel, participate, tracks, types::BatchEnd},
    };
    let mut pad = session(&crate::library::empty_chart(0).dance);
    let mut player = participate(0.);
    let mut menu = panel();
    menu.nav.open = false;
    let tracks = tracks(DevType::DancePad);
    let mut device = Claim {
        device: DevType::DancePad,
        source: Source {
            kind: SourceType::Keyboard,
            device: 0,
            channel: 0,
        },
        events: queue(),
    };
    for (nav, value) in [
        (NavButton::Start, 1.),
        (NavButton::Start, 1.),
        (NavButton::None, 0.),
    ] {
        device.events.push(InputEvent {
            source: device.source,
            device: device.device,
            hw: 0,
            button: 0,
            nav,
            value,
            time: 0,
        });
    }
    let effect = pad.events(&mut device, &mut player, &mut menu, &tracks);
    assert_eq!(effect.end, BatchEnd::Adjust);
    assert!(!menu.nav.open);
    assert!(pad.game().pressed(0));
    let effect = pad.events(&mut device, &mut player, &mut menu, &tracks);
    assert_eq!(effect.end, BatchEnd::Drained);
    assert!(!pad.game().pressed(0));
}

impl Session {
    pub(crate) fn draw_info(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut Artwork,
        overlay: &mut crate::instrument::Overlay,
        width: f32,
        menu: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if !menu {
            for row in self.counters(width) {
                art.detail
                    .dimensions
                    .screen_bottom(row.bottom)
                    .middle(row.x);
                art.detail.draw_bytes(painter, window, &row.text)?;
            }
        }
        overlay.paint_popups(painter, window, art)
    }
}

impl Feedback {
    pub(crate) fn draw(
        &self,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut Artwork,
        x: f32,
        y: f32,
        translate: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let depth = display::translation(0., 0., self.depth);
        painter.transformed(window, Layer::Model, &depth, |window| {
            painter.alpha(window, self.alpha, |window| {
                // The original step rating passes through translation twice.
                let rating = art.ratings.prepare(painter, self.label, translate)?;
                rating
                    .area()
                    .centered(x, y)
                    .stretch(self.width, self.height);
                rating.draw_simple(painter, window)?;
                Ok(())
            })
        })
    }
}
