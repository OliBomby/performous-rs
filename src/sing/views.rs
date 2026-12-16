//! Vocal views keep their own lyric cursors in track selection order.
use super::{
    ffi::{VocalFrame, VocalScene, Voices, Window},
    singer_position, skip_to,
};
use crate::{
    charts::ffi::{SungNote, VocalParts},
    graph::{
        self, Lyrics, VocalArt,
        ffi::{Line, Painter, SingTheme, SingerPosition},
    },
    playback::Singers,
};
use std::pin::Pin;

struct Singer {
    index: usize,
    art: VocalArt,
    lyrics: Lyrics,
}

#[derive(Default)]
pub struct VocalViews(Vec<Singer>);

impl VocalScene {
    fn lines<'a>(
        &self,
        lyrics: &'a mut Lyrics,
        notes: &[SungNote],
        position: SingerPosition,
    ) -> &'a [Line] {
        // Pausing hides the text without advancing the cursor, even when
        // the instrument menu changes playback state during this frame.
        if self.paused {
            return &[];
        }
        lyrics.prepare_lines(notes, self.time, position, self.karaoke, self.progressive);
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
        skip_to(
            time,
            self.0.iter().map(|singer| {
                singer
                    .lyrics
                    .next_begin(&parts.track(singer.index).line.notes)
            }),
        )
    }

    pub fn draw(
        &mut self,
        painter: &Painter,
        mut window: Pin<&mut Window>,
        parts: &VocalParts,
        singers: &mut Singers,
        theme: &mut SingTheme,
        frame: VocalFrame,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let count = self.0.len();
        let scene = &frame.scene;
        for (index, singer) in self.0.iter_mut().enumerate() {
            let position = singer_position(index, count, scene.instruments);
            let track = parts.track(singer.index);
            if scene.karaoke == 0 {
                singer.art.staff(
                    painter,
                    window.as_mut(),
                    (singer.index, track),
                    singers,
                    &frame,
                    position,
                )?;
            }
            for line in scene.lines(&mut singer.lyrics, &track.line.notes, position) {
                let text = if line.current {
                    &mut theme.lyrics_now
                } else {
                    &mut theme.lyrics_next
                };
                painter.alpha(window.as_mut(), line.alpha, |window| {
                    text.dimensions = line.position();
                    text.draw_lyrics(painter, window, &track.line, line)
                })?;
            }
            if scene.karaoke == 0 {
                singer
                    .art
                    .score(painter, window.as_mut(), singers, &track.name, position)?;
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

pub fn player_score(
    painter: &Painter,
    parts: &VocalParts,
    mode: u32,
) -> crate::graph::AssetResult<Box<PlayerScore>> {
    Ok(Box::new(PlayerScore {
        _theme: graph::sing_theme(painter)?,
        art: VocalArt::load(painter, parts.track(0), mode)?,
    }))
}

impl PlayerScore {
    pub fn draw(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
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
    use crate::charts::ffi::SungNote;
    #[test]
    fn paused_singers_keep_the_next_phrase_for_skip_and_resume() {
        let mut scene = VocalScene {
            time: 3.,
            paused: true,
            instruments: false,
            karaoke: 0,
            progressive: false,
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
        let pos = SingerPosition::Full;
        assert!(scene.lines(&mut lyrics, &notes, pos).is_empty());
        assert_eq!(lyrics.next_begin(&notes), 4.);
        scene.paused = false;
        assert_eq!(scene.lines(&mut lyrics, &notes, pos).len(), 1);
        assert_eq!(lyrics.next_begin(&notes), 11.);
        scene.time = 10.;
        scene.paused = true;
        assert!(scene.lines(&mut lyrics, &notes, pos).is_empty());
        assert_eq!(lyrics.next_begin(&notes), 11.);
        scene.paused = false;
        scene.karaoke = 2;
        assert_eq!(scene.lines(&mut lyrics, &notes, pos)[0].start, 2);
        lyrics.reset();
        assert_eq!(lyrics.next_begin(&notes), 4.);
    }
}
