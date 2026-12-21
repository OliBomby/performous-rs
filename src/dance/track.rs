//! Dance lane resources, camera and layer order. The shader receives the
//! cursor batch first, followed by arrows in chart order.
use super::{Session, ffi::*, layout, playable};
use crate::display::{self, ffi::Layer};
use crate::graph::{Image, ffi::SpriteDraw};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Lane {
    layout: Layout,
    batch: SpriteBatch,
    mine: Image,
    hold: Image,
    cursor: Image,
    arrows: Image,
    beat: Image,
}

pub fn lane(painter: &Painter, charts: &DanceTracks, tracks: &mut Tracks) -> Result<Box<Lane>> {
    let lane = Lane {
        layout: layout(""),
        batch: SpriteBatch::default(),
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

// Other standard libraries can select a different panel first in a
// chord. Give the compatibility sorter times only, never live scores.
#[cfg(any(all(test, performous_bridge), performous_native_sort))]
fn native_order(notes: &mut [Step]) -> Result<()> {
    let ends: Vec<_> = notes.iter().map(|note| note.end).collect();
    let order = crate::platform::reference::ffi::native_step_order(&ends)?;
    crate::platform::order::apply(notes, order);
    Ok(())
}

pub fn ordered_steps(chart: &Steps) -> Result<Vec<Step>> {
    let mut notes = playable(chart);
    #[cfg(not(performous_native_sort))]
    crate::platform::order::host().sort(&mut notes, |a, b| a.end < b.end);
    #[cfg(performous_native_sort)]
    if notes.len() > 1 {
        native_order(&mut notes)?;
    }
    Ok(notes)
}

impl Session {
    pub fn select_level(&mut self, charts: &DanceTracks, track: &str, level: i32) -> Result<bool> {
        let Ok(level) = u32::try_from(level) else {
            return Ok(false);
        };
        let Some(chart) = charts.tracks.get(charts.find_steps(track, level)) else {
            return Ok(false);
        };
        self.select_steps(track, level, ordered_steps(chart)?);
        Ok(true)
    }
}

#[derive(Default)]
struct SpriteBatch {
    draws: Vec<SpriteDraw>,
    vertices: Vec<Vertex>,
}

impl SpriteBatch {
    fn clear(&mut self) {
        self.draws.clear();
        self.vertices.clear();
    }

    fn push(&mut self, sprite: &Sprite, tail: Option<&Tail>) -> Result<()> {
        let start = i32::try_from(self.vertices.len())?;
        self.vertices.extend_from_slice(&sprite.icon.vertices);
        let after_icon = i32::try_from(self.vertices.len())?;
        if let Some(tail) = tail {
            self.vertices.extend_from_slice(&tail.vertices);
        }
        let end = i32::try_from(self.vertices.len())?;
        self.draws.push(SpriteDraw {
            block: sprite.block,
            first: [start, after_icon],
            counts: [after_icon - start, end - after_icon],
        });
        Ok(())
    }

    fn paint(&self, painter: &Painter, window: &mut DrawState, image: &Texture) -> Result<()> {
        Ok(painter.sprites(window, image, &self.draws, &self.vertices)?)
    }
}

// Feedback uses its own shader and must precede the next arrow, including
// arrows with the same end time on another panel.
fn same_run(a: &RenderedArrow, b: &RenderedArrow) -> bool {
    a.feedback.label.is_empty() && a.sprite.block.kind == b.sprite.block.kind
}

impl Lane {
    pub fn set_mode(&mut self, mode: &str) -> Result<()> {
        self.layout = layout(mode);
        if self.layout.panels == 0 {
            return Err(format!("Unknown track {mode}").into());
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        session: &mut Session,
        art: &mut Artwork,
        overlay: &mut Overlay,
        frame: LaneFrame<'_>,
    ) -> Result<()> {
        let height = painter.screen_height();
        let area = session.prepare_track(frame.time, &self.layout, frame.beats, overlay, height);
        let view = display::projection(height, area.center, 0., 0.75);
        painter.transformed(window, Layer::Frustum, &view, |window| {
            painter.transformed(window, Layer::Model, &area.transform, |window| {
                self.paint(painter, window, session, art)
            })?;
            session.draw_info(painter, window, art, overlay, area.width, frame.menu)
        })
    }

    fn paint(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        session: &Session,
        art: &mut Artwork,
    ) -> Result<()> {
        let scene = &session.scene;
        painter.strip(window, &self.beat, &scene.beats)?;
        let batch = &mut self.batch;
        batch.clear();
        for cursor in &scene.cursors {
            batch.push(cursor, None)?;
        }
        batch.paint(painter, window, &self.cursor)?;
        for run in scene.notes.chunk_by(same_run) {
            batch.clear();
            for arrow in run {
                let tail = arrow.has_tail.then(|| &scene.tails[arrow.tail_index]);
                batch.push(&arrow.sprite, tail)?;
            }
            let note = &run[run.len() - 1];
            let block = &note.sprite.block;
            let texture = match block.kind {
                2 => &self.hold,
                3 => &self.mine,
                _ => &self.arrows,
            };
            batch.paint(painter, window, texture)?;
            if !note.feedback.label.is_empty() {
                note.feedback.draw(
                    painter,
                    window,
                    art,
                    block.position[0],
                    session.cursor,
                    note.translate_rank,
                )?;
            }
        }
        Ok(())
    }
}

#[test]
fn unavailable_difficulties_keep_the_selected_chart() {
    use crate::charts::{dance_tracks, ffi::Arrow};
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
    assert!(pad.select_level(&charts, "dance-single", 2).unwrap());
    assert!(!pad.select_level(&charts, "dance-single", -1).unwrap());
    assert!(!pad.select_level(&charts, "dance-double", 2).unwrap());
    assert_eq!(pad.level(), 2);
    assert_eq!(pad.game().steps()[0].panel, 3);
    assert_eq!(pad.game().steps()[1].panel, 0);
}

#[test]
fn batches_stop_for_judgements_and_texture_changes() {
    let arrow = |kind, label| RenderedArrow {
        sprite: Sprite {
            block: display::dance_note(kind, 0.5, 1.25, 1., 0., 0.),
            icon: super::icon(2, kind == 2),
        },
        has_tail: kind == 2,
        tail_index: 0,
        translate_rank: false,
        feedback: Feedback {
            label,
            ..Feedback::default()
        },
    };
    let notes = [
        arrow(1, ""),
        arrow(1, "Perfect!"),
        arrow(1, ""),
        arrow(2, ""),
        arrow(2, "HOLD"),
        arrow(3, ""),
    ];
    let runs: Vec<_> = notes.chunk_by(same_run).collect();
    assert_eq!(
        runs.iter().map(|run| run.len()).collect::<Vec<_>>(),
        [2, 1, 2, 1]
    );
    let tail = Tail {
        vertices: [Default::default(); 6],
    };
    let mut batch = SpriteBatch::default();
    for note in runs[2] {
        batch.push(&note.sprite, Some(&tail)).unwrap();
    }
    assert_eq!(batch.vertices.len(), 20);
    assert_eq!(batch.draws[0].first, [0, 4]);
    assert_eq!(batch.draws[1].first, [10, 14]);
    assert_eq!(batch.draws[1].counts, [4, 6]);
    assert_eq!(batch.draws[1].block.kind, 2);
    assert_eq!(batch.draws[1].block.clock, 1.25);
    batch.clear();
    batch.push(&notes[5].sprite, None).unwrap();
    assert_eq!(batch.draws.len(), 1);
    assert_eq!(batch.draws[0].first, [0, 4]);
    assert_eq!(batch.draws[0].counts, [4, 0]);
    assert_eq!(batch.vertices.len(), 4);
    assert_eq!(batch.draws[0].block.kind, 3);
}

// Compare the complete permutation, including chord notes with equal ends.
#[test]
#[cfg(not(performous_native_sort))]
#[cfg(performous_bridge)]
fn same_end_order_matches_the_compiled_standard_library() {
    let order = crate::platform::order::host();
    for n in (0..=70).chain([97, 127, 128, 129, 255, 512, 2047, 8192]) {
        for case in 0..7 {
            let mut steps: Vec<_> = (0..n)
                .map(|i| Step {
                    panel: i as u32,
                    end: match case {
                        0 => 3.,
                        1 => (i / 4) as f64,
                        2 => ((n - i) / 3) as f64,
                        3 => (i * 13 % 19) as f64,
                        4 => i.min(n - i) as f64,
                        5 => {
                            if i % 2 == 0 {
                                -0.
                            } else {
                                0.
                            }
                        }
                        _ => (i * 71 % 283) as f64,
                    },
                    ..Step::default()
                })
                .collect();
            let mut reference = steps.clone();
            native_order(&mut reference).unwrap();
            order.sort(&mut steps, |a, b| a.end < b.end);
            assert!(
                steps
                    .iter()
                    .zip(&reference)
                    .all(|(a, b)| a.panel == b.panel),
                "length {n}, case {case}"
            );
        }
    }
}
