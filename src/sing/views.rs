//! Vocal views keep their own lyric cursors in track selection order.
use super::{
    singer_position, skip_to,
    types::{DrawState, VocalFrame, VocalScene, Voices},
};
use crate::{
    charts::types::{SungNote, VocalParts},
    display::{self, Layer},
    graph::{
        self, Lyrics, VocalArt,
        types::{Line, LyricLayout, Painter, SingTheme, SingerPosition},
    },
    playback::Singers,
};

// Distances are in screen widths. Choose the largest uniform text scale
// that fits a typical phrase and two rows, including their slide and shadow.
// Never let the lyrics currently being sung change a singer's position.
pub(super) struct LyricGrid {
    pub(super) columns: usize,
    row_height: f32,
    scale: f32,
    count: usize,
}

impl LyricGrid {
    pub(super) fn new(count: usize, height: f32) -> Self {
        const PHRASE_WIDTH: f32 = 0.56;
        const PAIR_HEIGHT: f32 = 0.175;
        let height = (height - 0.08).max(0.01); // leave room for the HUD
        let candidate = |columns: usize| {
            let row_height = height / count.div_ceil(columns) as f32;
            let scale = (row_height / PAIR_HEIGHT)
                .min(1. / (columns as f32 * PHRASE_WIDTH))
                .min(1.);
            Self {
                columns,
                row_height,
                scale,
                count,
            }
        };
        let mut best = candidate(if count < 4 { 1 } else { 2 });
        if count >= 4 {
            for columns in 3..=count {
                let grid = candidate(columns);
                if grid.scale > best.scale {
                    best = grid;
                }
            }
        }
        best
    }

    fn center(&self, index: usize) -> (f32, f32) {
        self.center_in(index, 1. / self.columns as f32, self.row_height)
    }

    pub(super) fn center_in(&self, index: usize, width: f32, height: f32) -> (f32, f32) {
        let row = index / self.columns;
        let rows = self.count.div_ceil(self.columns);
        let occupied = (self.count - row * self.columns).min(self.columns);
        let x = (index % self.columns) as f32 + 0.5 - occupied as f32 * 0.5;
        let y = row as f32 + 0.5 - rows as f32 * 0.5;
        (x * width, y * height)
    }

    fn layout(&self) -> LyricLayout {
        let mut layout = graph::layout(SingerPosition::Full, 2);
        layout.y = -0.5 * layout.spacing;
        // The model transform scales the whole pair, including its backdrop.
        // Measure and wrap in that same local coordinate system.
        let width = if self.columns == 1 { 1. } else { 0.94 };
        layout.width = width / (self.columns as f32 * self.scale);
        layout
    }
}

struct Singer {
    index: usize,
    art: VocalArt,
    lyrics: Lyrics,
    wrap_width: f32,
}

#[derive(Default)]
pub struct VocalViews(Vec<Singer>);

impl VocalScene {
    fn lines<'a>(
        &self,
        lyrics: &'a mut Lyrics,
        notes: &[SungNote],
        layout: LyricLayout,
        mut wrap: impl FnMut(std::ops::Range<usize>) -> Vec<usize>,
    ) -> &'a [Line] {
        // Pausing hides the text without advancing the cursor, even when
        // the instrument menu changes playback state during this frame.
        if self.paused {
            return &[];
        }
        lyrics.prepare_lines_with(notes, self.time, layout, self.progressive, |row| {
            if self.lyric_wrap {
                wrap(row)
            } else {
                Vec::new()
            }
        });
        lyrics.visible()
    }
}

impl VocalViews {
    pub fn load(
        &mut self,
        painter: &Painter,
        parts: &VocalParts,
        voices: &Voices,
        mode: u32,
    ) -> crate::graph::AssetResult<()> {
        self.clear();
        for &index in &voices.visible {
            let index = usize::from(index).min(parts.tracks.len());
            let art = VocalArt::load(painter, parts.track(index), mode)?;
            self.0.push(Singer {
                index,
                art,
                lyrics: Lyrics::default(),
                wrap_width: 0.,
            });
        }
        Ok(())
    }

    pub fn empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn reset(&mut self) {
        for singer in &mut self.0 {
            singer.lyrics.reset();
        }
    }

    pub fn skip(&self, parts: &VocalParts, time: f64) -> f64 {
        self.skip_with_gap(parts, time, 0.)
    }

    pub(super) fn skip_with_gap(&self, parts: &VocalParts, time: f64, gap: f64) -> f64 {
        skip_to(
            time,
            self.0.iter().map(|singer| {
                singer
                    .lyrics
                    .next_begin(&parts.track(singer.index).line.notes)
                    + gap
            }),
        )
    }

    pub(crate) fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        parts: &VocalParts,
        singers: &mut Singers,
        theme: &mut SingTheme,
        frame: VocalFrame,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let count = self.0.len();
        let scene = &frame.scene;
        let grid = (scene.karaoke != 0 && count >= 2 && (!scene.instruments || count >= 3))
            .then(|| LyricGrid::new(count, painter.screen_height()));
        for (index, singer) in self.0.iter_mut().enumerate() {
            let position = singer_position(index, count, scene.instruments);
            let track = parts.track(singer.index);
            if scene.karaoke == 0 {
                singer.art.staff(
                    painter,
                    window,
                    (singer.index, track),
                    singers,
                    &frame,
                    position,
                )?;
            }
            let layout = grid
                .as_ref()
                .map_or_else(|| graph::layout(position, scene.karaoke), LyricGrid::layout);
            let wrap_width = if scene.lyric_wrap { layout.width } else { 0. };
            if singer.wrap_width != wrap_width {
                singer.lyrics.reset();
                singer.wrap_width = wrap_width;
            }
            let lines = scene.lines(&mut singer.lyrics, &track.line.notes, layout, |row| {
                theme.wrap_lyrics(&track.line, row, layout.width)
            });
            let mut draw = |window: &mut DrawState| {
                theme.draw_lyrics(
                    painter,
                    window,
                    &track.line,
                    lines,
                    index,
                    scene.lyric_shadow,
                )
            };
            if let Some(grid) = &grid {
                let (x, y) = grid.center(index);
                let transform = display::positioned(x, y, 0., grid.scale);
                painter.transformed(window, Layer::Model, &transform, draw)?;
            } else {
                draw(window)?;
            }
            if scene.karaoke == 0 {
                singer
                    .art
                    .score(painter, window, singers, &track.name, position)?;
            }
        }
        Ok(())
    }
}

/// Player selection creates the same theme and staff as the singing screen,
/// even though it draws only the scores at the top of the screen.
pub struct PlayerScore {
    _theme: SingTheme,
    art: VocalArt,
}

pub(crate) fn player_score(
    painter: &Painter,
    parts: &VocalParts,
    mode: u32,
) -> crate::graph::AssetResult<PlayerScore> {
    Ok(PlayerScore {
        _theme: graph::sing_theme(painter)?,
        art: VocalArt::load(painter, parts.track(0), mode)?,
    })
}

impl PlayerScore {
    pub(crate) fn draw(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        singers: &mut Singers,
        parts: &VocalParts,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.art.score(
            painter,
            window,
            singers,
            &parts.track(0).name,
            SingerPosition::Top,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charts::types::SungNote;

    #[test]
    fn karaoke_grid_balances_width_and_height_without_moving_idle_parts() {
        for (height, count, columns) in [
            (9. / 16., 3, 1),
            (9. / 16., 4, 2),
            (9. / 16., 6, 2),
            (9. / 16., 9, 3),
            (3. / 4., 9, 2),
            (9. / 21., 8, 3),
        ] {
            let grid = LyricGrid::new(count, height);
            assert_eq!(grid.columns, columns, "{count} parts, height {height}");
            let layout = grid.layout();
            let width = layout.width * grid.scale;
            for i in 0..count {
                let (x, y) = grid.center(i);
                assert!(x.abs() + width / 2. <= 0.50001);
                // Allow a full row of travel as the preview slides up.
                let reach = 2. * layout.spacing * grid.scale;
                assert!(y.abs() + reach <= height / 2.);
                for j in 0..i {
                    let (other_x, other_y) = grid.center(j);
                    assert!((x - other_x).abs() >= width || (y - other_y).abs() >= 2. * reach);
                }
            }
        }
        let grid = LyricGrid::new(5, 9. / 16.);
        assert_eq!(grid.center(4).0, 0.);
    }

    #[test]
    fn solo_and_grid_karaoke_use_the_same_strict_four_second_preview() {
        let mut scene = VocalScene {
            time: 1.,
            paused: false,
            instruments: false,
            karaoke: 2,
            progressive: true,
            lyric_wrap: true,
            lyric_shadow: false,
        };
        let mut notes = [
            SungNote {
                begin: 0.,
                end: 6.,
                kind: b':',
                ..Default::default()
            },
            SungNote {
                kind: b'-',
                ..Default::default()
            },
            SungNote {
                begin: 14.,
                end: 15.,
                kind: b':',
                ..Default::default()
            },
        ];
        for layout in [
            graph::layout(SingerPosition::Full, 2),
            LyricGrid::new(8, 9. / 16.).layout(),
        ] {
            for start in [6., 14.] {
                let mut lyrics = Lyrics::default();
                notes[2].begin = start;
                for time in [1., start - 4.] {
                    scene.time = time;
                    let lines = scene.lines(&mut lyrics, &notes, layout, |_| vec![]);
                    assert_eq!(lines.len(), usize::from(time <= notes[0].end));
                    assert_eq!(lyrics.next_begin(&notes), start);
                }
                scene.time = start - 3.99;
                let lines = scene.lines(&mut lyrics, &notes, layout, |_| vec![]);
                let next = lines.last().unwrap();
                assert_eq!(next.start, 2);
                assert_eq!(next.current, scene.time > notes[0].end);
            }
        }
    }

    #[test]
    fn paused_singers_keep_the_next_phrase_for_skip_and_resume() {
        let mut scene = VocalScene {
            time: 3.,
            paused: true,
            instruments: false,
            karaoke: 0,
            progressive: false,
            lyric_wrap: false,
            lyric_shadow: false,
        };
        let mut lyrics = Lyrics::default();
        let notes = [
            SungNote {
                begin: 4.,
                end: 5.,
                kind: b':',
                ..Default::default()
            },
            SungNote {
                kind: b'-',
                ..Default::default()
            },
            SungNote {
                begin: 11.,
                end: 12.,
                kind: b':',
                ..Default::default()
            },
        ];
        let pos = graph::layout(SingerPosition::Full, 0);
        let disabled = |_| panic!("wrapping disabled");
        assert!(scene.lines(&mut lyrics, &notes, pos, disabled).is_empty());
        assert_eq!(lyrics.next_begin(&notes), 4.);
        scene.paused = false;
        assert_eq!(scene.lines(&mut lyrics, &notes, pos, disabled).len(), 1);
        assert_eq!(lyrics.next_begin(&notes), 11.);
        scene.time = 10.;
        scene.paused = true;
        assert!(scene.lines(&mut lyrics, &notes, pos, disabled).is_empty());
        assert_eq!(lyrics.next_begin(&notes), 11.);
        scene.paused = false;
        scene.karaoke = 2;
        assert_eq!(scene.lines(&mut lyrics, &notes, pos, disabled)[0].start, 2);
        lyrics.reset();
        assert_eq!(lyrics.next_begin(&notes), 4.);
    }
}
