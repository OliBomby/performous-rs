//! A singer's staff follows the visible pitch range at four semitones per
//! second. The chart stays on the song. Only draw data survives between frames.
use super::types::{Award, Bar, Range, SingerPosition, Staff, StaffDraw, StaffFrame};
use super::{fixed, placement, project, scale};
use crate::{animation::Animation, charts::types::VocalPart, vocals};

pub struct Graph {
    fixed: Option<Range>,
    top: Animation,
    bottom: Animation,
    staff: Staff,
    frame: StaffFrame,
}

pub fn graph(vocal: &VocalPart, mode: u32) -> Graph {
    let notes = &vocal.line.notes;
    let top = Animation::new(f64::from(vocal.high), 4.0);
    let bottom = Animation::new(f64::from(vocal.low), 4.0);
    Graph {
        fixed: fixed(mode, vocal.high - vocal.low).then(|| scale(notes, vocal.low, vocal.high, 0.0, false)),
        top,
        bottom,
        staff: Staff::default(),
        frame: StaffFrame::default(),
    }
}

impl StaffFrame {
    // All bars use eight vertices. The same offsets serve any shorter run.
    fn push_bar(&mut self, bar: Bar, golden: bool, power: f32) -> Result<(), &'static str> {
        let start = self.bars.len();
        self.bars.push(bar.vertices);
        let count = if let Some(StaffDraw::Bars {
            golden: previous,
            range,
            power: highlight,
        }) = self.draws.last_mut()
            && *previous == golden
            && *highlight <= 0.
        {
            range.end += 1;
            *highlight = power;
            range.len()
        } else {
            self.draws.push(StaffDraw::Bars {
                golden,
                range: start..start + 1,
                power,
            });
            1
        };
        if count > self.first.len() {
            let end = i32::try_from(count * 8).map_err(|_| "Too many staff vertices")?;
            self.first.push(end - 8);
            self.counts.push(8);
        }
        Ok(())
    }
}

impl Graph {
    #[cfg(test)]
    fn is_fixed(&self) -> bool {
        self.fixed.is_some()
    }

    pub(crate) fn range(&self, vocal: &VocalPart, time: f64) -> Range {
        self.fixed.unwrap_or_else(|| {
            let notes = vocal.line.notes.get(self.staff.first..).unwrap_or_default();
            scale(notes, vocal.low, vocal.high, time, true)
        })
    }

    pub fn frame(&self) -> &StaffFrame {
        &self.frame
    }

    pub fn prepare(
        &mut self,
        vocal: &VocalPart,
        highlights: &[vocals::types::Highlight],
        time: f64,
        position: SingerPosition,
        difficulty: u32,
        aspect: f32,
    ) -> Result<(), &'static str> {
        let notes = &vocal.line.notes;
        self.staff.scroll(notes, time);
        let range = self.range(vocal, time);
        if range.min2 <= range.max2 {
            self.top
                .set_target(self.top.target().clamp(range.max2.into(), range.max1.into()));
            self.bottom
                .set_target(self.bottom.target().clamp(range.min1.into(), range.min2.into()));
        }
        let layout = placement(position);
        let frame = &mut self.frame;
        frame.view = project(
            time,
            self.top.get(),
            self.bottom.get(),
            layout.height,
            layout.x,
            layout.y,
        );
        frame.alpha = self.staff.alpha;
        frame.bars.clear();
        frame.draws.clear();
        frame.stars.clear();
        if frame.alpha == 0.0 {
            return Ok(());
        }
        let view = &frame.view;
        frame.x = layout.x;
        frame.y = layout.y;
        frame.width = layout.width;
        frame.height = (view.max - view.min - 13.0) * view.unit;
        frame.texture_top = (-view.min - 7.0) / 12.0;
        frame.texture_bottom = (-view.max + 6.0) / 12.0;
        let full = vocals::full(difficulty);
        let height = (2.0 * full) as f32;
        frame.wave_width = (vocals::nonzero(difficulty) - full) as f32;

        // Preserve note order within both layers. The pitch wave is drawn
        // between the last bar and the first star.
        for (index, note) in notes.iter().enumerate().take(self.staff.end).skip(self.staff.first) {
            // A visible part with no microphone has no live feedback.
            let light = highlights.get(index);
            let mut offset = 0.0;
            for &color in light.into_iter().flat_map(|note| &note.stars) {
                frame.stars.push(Award {
                    star: frame.view.star(note, offset, layout.small_stars),
                    color,
                });
                offset += 0.8;
            }

            let power = light.map_or(f32::NAN, |note| note.power);
            match note.kind {
                b'-' => continue,
                b':' | b'+' | b'*' | b'G' => {
                    frame.push_bar(frame.view.bar(note, height), matches!(note.kind, b'*' | b'G'), power)?
                }
                b'F' | b'R' => frame.draws.push(StaffDraw::Freestyle {
                    strip: frame.view.freestyle(note, aspect),
                    power,
                }),
                _ => return Err("Unknown note type: don't know how to render"),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::WALL,
        charts::{types::SungNote, vocal_part},
        vocals::types::StarColor,
    };

    #[test]
    fn configured_scale_modes_select_the_original_staff() {
        use crate::settings::{blank_item, registry};
        let vocal = vocal_part("Songname", "Songname");
        let key = "game/notegraphscalingmode";
        for mode in 0..=5 {
            let mut config = registry();
            let mut setting = blank_item("uint");
            setting.set_count(mode).unwrap();
            *config.setup_item(key.into()) = setting;
            let value = config.snapshot(key).count().unwrap();
            assert_eq!(graph(&vocal, value.into()).is_fixed(), mode != 0);
        }
    }

    #[test]
    fn fixed_staff_uses_sung_extrema_for_both_time_windows() {
        use crate::charts::types::Syllable;
        for (low, high, pitches, kinds, min, max) in [
            (0., 0., &[0.][..], &b":"[..], 0., 0.),
            (0., 0., &[0., 1., 3.], b":::", 0., 3.),
            (0., 2., &[1., 2., 3.], b":::", 1., 3.),
            (2., 5., &[0., 2., 3.], b":::", 0., 3.),
            (0., 3., &[0., 3., 1.], b":-:", 0., 1.),
        ] {
            let mut vocal = vocal_part("Songname", "Songname");
            vocal.low = low;
            vocal.high = high;
            for (index, (&pitch, &kind)) in pitches.iter().zip(kinds).enumerate() {
                vocal.line.append(Syllable {
                    pitch,
                    kind,
                    text: "A".into(),
                    begin: index as f64,
                    end: index as f64 + 1.,
                    ..Default::default()
                });
            }
            let staff = graph(&vocal, 1);
            for time in [0., 1.] {
                let range = staff.range(&vocal, time);
                assert_eq!([range.min1, range.max1, range.min2, range.max2], [min, max, min, max]);
            }
        }
    }

    #[test]
    fn projection_follows_pitch_and_keeps_stars_above_the_wave() {
        let mut vocal = vocal_part("Vocals", "Vocals");
        vocal.low = 50.;
        vocal.high = 80.;
        for (i, &kind) in b":+-*GFR".iter().enumerate() {
            vocal.line.notes.push(SungNote {
                begin: i as f64 * 0.25,
                end: (i + 1) as f64 * 0.25,
                kind,
                pitch: 60.,
                previous: 60.,
                ..Default::default()
            });
        }
        let mut graph = graph(&vocal, 2);
        let mut feedback = vocals::types::Highlights::default();
        feedback.reset_power(vocal.line.notes.len());
        let light = &mut feedback.notes[3];
        light.power = 0.75;
        light.stars = vec![
            StarColor {
                r: 1.,
                g: 0.,
                b: 0.,
                a: 1.
            };
            2
        ];
        graph
            .prepare(&vocal, &feedback.notes, 0., SingerPosition::Full, 1, 2.)
            .unwrap();
        assert_eq!((graph.frame().view.min, graph.frame().view.max), (43., 87.));
        WALL.with(|clock| clock.set(clock.get() + 500_000_000));
        graph
            .prepare(&vocal, &feedback.notes, 0., SingerPosition::Full, 1, 2.)
            .unwrap();
        let frame = graph.frame();
        assert_eq!((frame.view.min, frame.view.max), (45., 85.));
        assert_eq!(frame.wave_width, 0.5);
        assert_eq!(frame.bars.len(), 4);
        assert!(matches!(
            frame.draws.as_slice(),
            [
                StaffDraw::Bars { golden: false, .. },
                StaffDraw::Bars {
                    golden: true,
                    power: 0.75,
                    ..
                },
                StaffDraw::Bars { golden: true, .. },
                StaffDraw::Freestyle { .. },
                StaffDraw::Freestyle { .. }
            ]
        ));
        assert_eq!(frame.stars.len(), 2);
        assert!(frame.stars[1].star.x < frame.stars[0].star.x);
        let mut unscored = super::graph(&vocal, 2);
        unscored.prepare(&vocal, &[], 0., SingerPosition::Full, 1, 2.).unwrap();
        assert!(unscored.frame().stars.is_empty());
        assert_eq!(unscored.frame().draws.len(), 6);
        assert!(
            unscored
                .frame()
                .draws
                .iter()
                .all(|draw| matches!(draw,StaffDraw::Bars{power,..}|StaffDraw::Freestyle{power,..} if power.is_nan()))
        );
        graph.prepare(&vocal, &[], 20., SingerPosition::Full, 1, 2.).unwrap();
        assert_eq!(graph.frame().alpha, 0.);
        assert!(graph.frame().bars.is_empty() && graph.frame().stars.is_empty());
    }
}

#[test]
fn runs_split_after_highlights_and_on_texture_changes() {
    let mut frame = StaffFrame::default();
    for (i, (golden, power)) in [(false, 0.), (false, 0.6), (false, 0.), (true, 0.), (true, 0.)]
        .into_iter()
        .enumerate()
    {
        let mut bar = Bar::default();
        bar.vertices[0].position[0] = i as f32;
        frame.push_bar(bar, golden, power).unwrap();
    }
    let ranges: Vec<_> = frame
        .draws
        .iter()
        .map(|d| match d {
            StaffDraw::Bars { range, .. } => range.clone(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(ranges, [0..2, 2..3, 3..5]);
    assert_eq!(frame.first, [0, 8]);
    assert_eq!(frame.counts, [8, 8]);
    assert_eq!(frame.bars[3..5].as_flattened()[8].position[0], 4.);
}
