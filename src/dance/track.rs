//! Dance lane resources, camera and layer order. The shader receives the
//! cursor batch first, followed by arrows in chart order.
use super::{Session, layout, playable, types::*};
use crate::display::{self, types::Layer};
use crate::graph::Image;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Lane {
    layout: Layout,
    mine: Image,
    hold: Image,
    cursor: Image,
    arrows: Image,
    beat: Image,
}

pub(crate) fn lane(painter: &Painter, charts: &DanceTracks, tracks: &mut Tracks) -> Result<Box<Lane>> {
    let lane = Lane {
        layout: layout(""),
        beat: painter.image("dancebeat.svg")?,
        arrows: painter.image("arrows.svg")?,
        cursor: painter.image("arrows_cursor.svg")?,
        hold: painter.image("arrows_hold.svg")?,
        mine: painter.image("mine.svg")?,
    };
    tracks.add_dance(charts);
    if !tracks.start(0) {
        return Err("Could not find any dance tracks.".into());
    }
    Ok(Box::new(lane))
}

pub(crate) fn ordered_steps(chart: &Steps) -> Vec<Step> {
    let mut notes = playable(chart);
    notes.sort_by(|a, b| a.end.total_cmp(&b.end));
    notes
}

impl Session {
    pub(crate) fn select_level(&mut self, charts: &DanceTracks, track: &str, level: i32) -> bool {
        let Ok(level) = u32::try_from(level) else {
            return false;
        };
        let Some(chart) = charts.tracks.get(charts.find_steps(track, level)) else {
            return false;
        };
        self.select_steps(track, level, ordered_steps(chart));
        true
    }
}

impl Lane {
    pub(crate) fn set_mode(&mut self, mode: &str) -> Result<()> {
        self.layout = layout(mode);
        if self.layout.panels == 0 {
            return Err(format!("Unknown track {mode}").into());
        }
        Ok(())
    }

    pub(crate) fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        session: &mut Session,
        art: &mut Artwork,
        overlay: &mut Overlay,
        frame: LaneFrame<'_>,
    ) -> Result<()> {
        let height = painter.screen_height();
        let area = session.prepare_track(frame.time, &self.layout, frame.beats, overlay, height)?;
        let view = display::projection(height, area.center, 0., 0.75);
        window.transformed(Layer::Frustum, &view, |window| {
            window.transformed(Layer::Model, &area.transform, |window| {
                self.paint(painter, window, session, art)
            })?;
            session.draw_info(painter, window, art, overlay, area.width, frame.menu)
        })
    }

    fn paint(&mut self, painter: &Painter, window: &mut DrawState, session: &Session, art: &mut Artwork) -> Result<()> {
        let scene = &session.scene;
        painter.strip(window, &self.beat, &scene.beats)?;
        for run in &scene.runs {
            let texture = match run.kind {
                0 => &self.cursor,
                2 => &self.hold,
                3 => &self.mine,
                _ => &self.arrows,
            };
            let draws = &scene.draws[run.draws.clone()];
            painter.sprites(window, texture, draws, &scene.vertices[run.vertices.clone()])?;
            if !run.feedback.label.is_empty() {
                let x = draws.last().unwrap().block.position[0];
                run.feedback
                    .draw(painter, window, art, x, session.cursor, run.translate_rank)?;
            }
        }
        Ok(())
    }
}

#[test]
fn unavailable_difficulties_keep_the_selected_chart() {
    use crate::charts::{dance_tracks, types::Arrow};
    let charts = dance_tracks(
        vec![Steps {
            mode: "dance-single".into(),
            difficulty: 2,
            arrows: vec![
                Arrow {
                    begin: 1.,
                    end: 3.,
                    panel: 0,
                    kind: b'2',
                    phase: 0.,
                },
                Arrow {
                    begin: 2.,
                    end: 2.,
                    panel: 3,
                    kind: b'M',
                    phase: 0.,
                },
            ],
            ..Default::default()
        }],
        vec![],
    );
    let mut pad = super::session(&charts);
    assert!(pad.select_level(&charts, "dance-single", 2));
    assert!(!pad.select_level(&charts, "dance-single", -1));
    assert!(!pad.select_level(&charts, "dance-double", 2));
    assert_eq!(pad.level(), 2);
    assert_eq!(pad.game().steps()[0].panel, 3);
    assert_eq!(pad.game().steps()[1].panel, 0);
}

#[test]
fn batches_stop_for_judgements_and_texture_changes() {
    let mut scene = Scene::default();
    let hold = Arrow {
        index: 0,
        x: 0.,
        y: 0.,
        kind: 2,
        middle: 0.3,
        length: 0.6,
        glow: false,
        holding: true,
    };
    for (kind, label) in [(1, ""), (1, "Perfect!"), (1, ""), (2, ""), (2, "HOLD"), (3, "")] {
        scene
            .push(
                display::dance_note(kind, 0.5, 1.25, 1., 0., 0.),
                2,
                (kind == 2).then_some(&hold),
                Feedback {
                    label,
                    ..Default::default()
                },
                false,
            )
            .unwrap();
    }
    assert_eq!(
        scene.runs.iter().map(|r| r.draws.len()).collect::<Vec<_>>(),
        [2, 1, 2, 1]
    );
    assert_eq!(scene.runs[2].vertices, 12..32);
    assert_eq!(scene.draws[3].first, [0, 4]);
    assert_eq!(scene.draws[4].first, [10, 14]);
    assert_eq!(scene.draws[4].counts, [4, 6]);
    assert_eq!(scene.draws[5].first, [0, 4]);
    assert_eq!(scene.draws[5].counts, [4, 0]);
}
