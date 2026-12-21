//! Browser media, cover carousel and foreground labels. Keep time reads
//! separate: opening a cover or uploading video can advance the audio clock.
use super::{
    BrowserArt, Screen,
    art::Result,
    jukebox_title, queued_cover,
    types::{Carousel, Chart, Cover, DrawState, Frame, Matrix, Output, Painter},
};
use crate::{
    display::{self, types::Layer},
    settings::Binding,
    textures::types::Uv,
};

fn preview_time(time: f64, length: f64) -> f64 {
    // The transport can report NaN while a decoder opens. Preserve the
    // comparison order even with an unknown or negative duration.
    if time < 0. {
        0.
    } else if time > length {
        length
    } else {
        time
    }
}

fn transform(cover: &Cover) -> Matrix {
    crate::display::cover_transform(cover.x, cover.y, cover.z, cover.angle)
}

pub(super) struct FrameSettings {
    delay: Binding,
    date: Binding,
    difficulty: Binding,
}

impl BrowserArt {
    fn bindings(&self, painter: &Painter) -> &FrameSettings {
        self.settings.get_or_init(|| {
            let config = painter.settings();
            FrameSettings {
                delay: config.setting("audio/video_delay"),
                date: config.setting("game/datetime_format"),
                difficulty: config.setting("game/difficulty"),
            }
        })
    }

    fn delayed(&self, output: &Output, painter: &Painter) -> Result<f64> {
        Ok(output.position() - f64::from(self.bindings(painter).delay.get().decimal()?))
    }

    pub fn prepare_media(&mut self, output: &Output, painter: &Painter) -> Result<()> {
        self.media.prepare(painter, self.delayed(output, painter)?)
    }
}

impl Frame<'_> {
    fn scores(&self, settings: &FrameSettings, song: &Chart, label: &mut String) -> Result<()> {
        let format = settings.date.get();
        let date = std::str::from_utf8(format.selected_option()?)?;
        let level = settings.difficulty.get().count()?;
        self.book
            .append_panel(song, self.locale, level, date, label)
    }
}

impl Screen {
    fn media(
        &self,
        frame: &Frame<'_>,
        height: f32,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut BrowserArt,
    ) -> Result<()> {
        if !frame.songs.visible().is_empty() {
            let far = display::configured_background(painter.settings())?;
            painter.transformed(window, Layer::Model, &far, |window| -> Result<()> {
                let length = frame.output.duration();
                let time = preview_time(art.delayed(frame.output, painter)?, length);
                if art.media.has_movie() {
                    art.media
                        .draw_movie(painter, window, time, Some(&art.default))?;
                    return Ok(());
                }
                painter.image_at(window, &art.default, &painter.area(&art.default))?;
                if art.media.has_picture() {
                    let image = &art.media.picture;
                    let storage = image.storage();
                    let area = storage.area;
                    let bg = self.backdrop(storage.width as f32, area.aspect);
                    if bg.zoom {
                        let scale = display::scale(bg.scale, bg.scale, bg.scale);
                        painter.transformed(window, Layer::Model, &scale, |window| {
                            painter.image_at(window, image, &area)
                        })?;
                    } else {
                        // This path uses repeat wrapping with the existing blend mode.
                        let uv = Uv {
                            left: bg.left,
                            top: 0.,
                            right: bg.right,
                            bottom: 5.,
                        };
                        painter.paint_quad(window, image, &area.quad(height, uv, false, &[]))?;
                    }
                }
                Ok(())
            })?;
        }
        if self.jukebox() {
            return Ok(());
        }
        let theme = art.theme.as_ref().ok_or("Missing browser theme")?;
        for image in [&art.ground, &theme.bg] {
            painter.image_at(window, image, &painter.area(image))?;
        }
        let mut layout = Carousel {
            current: frame.songs.target(),
            total: frame.songs.visible().len(),
            height,
            ..Carousel::default()
        };
        let selection = frame.songs.selection().and_then(crate::library::Song::read);
        let beats = if let Some(song) = selection.as_deref()
            && self.follow_beats(song, &mut layout)
        {
            layout.seconds = art.delayed(frame.output, painter)?;
            song.timeline.beats.as_slice()
        } else {
            &[]
        };
        let covers = self.carousel(layout, beats);
        drop(selection);
        for cover in &covers.entries[..covers.count] {
            art.covers.carousel(
                painter,
                window,
                frame
                    .songs
                    .song_at(cover.index)
                    .and_then(crate::library::Song::read)
                    .as_deref()
                    .ok_or("Missing carousel song")?,
                &transform(cover),
                cover.brightness,
            )?;
        }
        let playlist = frame.queue.snapshot();
        let c = covers.queue_brightness;
        let tint = display::diagonal(c, c, c, 1.);
        painter.transformed(window, Layer::Color, &tint, |window| {
            let count = playlist.items().len();
            for (index, entry) in playlist.items().iter().enumerate().rev() {
                let item = queued_cover(index, count);
                art.covers.queued(
                    painter,
                    window,
                    entry.song.read().as_deref().ok_or("Missing queued song")?,
                    &transform(&item),
                )?;
            }
            Ok(())
        })
    }

    pub fn paint(
        &mut self,
        frame: &Frame<'_>,
        painter: &Painter,
        window: &mut DrawState,
        art: &mut BrowserArt,
    ) -> Result<()> {
        let height = painter.screen_height();
        self.media(frame, height, painter, window, art)?;
        let selected_chart = frame.songs.selection().and_then(crate::library::Song::read);
        let selected = selected_chart.as_deref();
        if let Some(song) = selected {
            if let Some(label) = self.present_song(song) {
                frame.scores(art.bindings(painter), song, label)?;
            }
        } else {
            self.present_empty(frame.songs.kind());
        }
        let theme = art.theme.as_mut().ok_or("Missing browser theme")?;
        if self.jukebox() {
            let position = frame.output.position();
            if let Some(song) = selected
                && jukebox_title(
                    position,
                    frame.output.duration(),
                    art.media.has_picture() || art.media.has_movie(),
                )
            {
                let cover = &song.cover.bytes;
                if !cover.is_empty() {
                    let image = art.covers.load(painter, cover)?;
                    let storage = image.storage();
                    if !storage.empty() {
                        let mut area = storage.area;
                        super::jukebox_cover(&mut area, &theme.song.dimensions, height);
                        painter.place_image(window, image, &area)?;
                    }
                }
                theme.song.draw_bytes(painter, window, self.caption())?;
            }
        } else {
            theme.song.draw_bytes(painter, window, self.caption())?;
            let queue_empty = self.menu() == 0 && frame.queue.empty();
            theme.order.draw_bytes(
                painter,
                window,
                self.order_text(
                    selected.is_none(),
                    frame.songs.kind(),
                    frame.songs.order() as u16,
                    queue_empty,
                ),
            )?;
            if let Some(song) = selected {
                self.prepare_instruments(song, height);
                painter.triangles(window, &art.instruments, self.icon_vertices())?;
            }
            theme
                .hiscores
                .draw_bytes(painter, window, self.score_text())?;
        }
        if self.popup_open() {
            art.popup
                .titles(painter, window, self.playlist_titles(), self.popup_index())?;
        }
        Ok(())
    }
}

#[test]
fn preview_clock_handles_opening_audio_and_clamps_only_the_render_time() {
    assert!(preview_time(f64::NAN, 1.).is_nan());
    assert_eq!(preview_time(2., f64::NAN), 2.);
    assert_eq!(preview_time(-0.2, -1.), 0.);
    assert_eq!(preview_time(2., -1.), -1.);
    assert_eq!(preview_time(1.2, 1.), 1.);
}
