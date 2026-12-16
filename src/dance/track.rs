//! Dance lane resources, camera and layer order. The shader receives the
//! entire cursor batch, then one arrow and its optional tail per draw.
use super::{Session, ffi::*, layout, playable};
use crate::display::{self, ffi::Layer};
use cxx::SharedPtr;
use std::pin::Pin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Lane {
    layout: Layout,
    mine: SharedPtr<Texture>,
    hold: SharedPtr<Texture>,
    cursor: SharedPtr<Texture>,
    arrows: SharedPtr<Texture>,
    beat: SharedPtr<Texture>,
}

pub fn lane(painter: &Painter, charts: &DanceTracks, tracks: &mut Tracks) -> Result<Box<Lane>> {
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

pub fn ordered_steps(chart: &Steps) -> Result<Vec<Step>> {
    let mut notes = playable(chart);
    if notes.len() > 1 {
        sort_steps(&mut notes)?;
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

impl Lane {
    pub fn set_mode(&mut self, mode: &str) -> Result<()> {
        self.layout = layout(mode);
        if self.layout.panels == 0 {
            return Err(format!("Unknown track {mode}").into());
        }
        Ok(())
    }

    pub fn draw(
        &self,
        painter: &Painter,
        window: Pin<&mut Window>,
        session: &mut Session,
        art: &mut Artwork,
        overlay: &mut Overlay,
        frame: LaneFrame<'_>,
    ) -> Result<()> {
        let height = painter.screen_height();
        let area = session.prepare_track(frame.time, &self.layout, frame.beats, overlay, height);
        let view = display::projection(height, area.center, 0., 0.75);
        painter.transformed(window, Layer::Frustum, &view, |mut window| {
            painter.transformed(window.as_mut(), Layer::Model, &area.transform, |window| {
                self.paint(painter, window, session, art)
            })?;
            session.draw_info(painter, window, art, overlay, area.width, frame.menu)
        })
    }

    fn paint(
        &self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        session: &Session,
        art: &mut Artwork,
    ) -> Result<()> {
        let scene = &session.scene;
        painter.strip(window.as_mut(), &self.beat, &scene.beats)?;
        painter.sprites(window.as_mut(), &self.cursor, &scene.cursors, &[])?;
        for note in &scene.notes {
            let block = &note.sprite.block;
            let texture = match block.kind {
                2 => &self.hold,
                3 => &self.mine,
                _ => &self.arrows,
            };
            let tail = if note.has_tail {
                scene.tails[note.tail_index].vertices.as_slice()
            } else {
                &[]
            };
            painter.sprites(
                window.as_mut(),
                texture,
                std::slice::from_ref(&note.sprite),
                tail,
            )?;
            if !note.feedback.label.is_empty() {
                note.feedback.draw(
                    painter,
                    window.as_mut(),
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
