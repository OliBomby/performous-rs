//! Artwork for the between-song screen. Keep the last popup width and the
//! cover cache across visits. Font textures belong to the current theme.
use super::{Covers, MenuFrame, Snapshot};

pub(crate) enum ArtUpdate {
    Camera,
    Graphics,
    ReleaseTheme,
    ReleaseSources,
}
use crate::{
    browser::CoverCache,
    display,
    graph::{
        self,
        types::{DrawState, Painter, PlaylistScreenTheme},
    },
    menu::Popup,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub struct Art {
    theme: Option<PlaylistScreenTheme>,
    popup: Popup,
    cache: CoverCache,
    media: graph::Media,
}

pub fn art() -> Box<Art> {
    Box::default()
}

impl MenuFrame<'_> {
    pub(super) fn columns(&self, index: usize) -> (&str, Option<&str>) {
        let caption = &self.titles[index];
        // Schedule appends the time to song captions. The last row opens settings.
        if index + 1 < self.titles.len()
            && let Some((title, time)) = caption.rsplit_once(' ')
        {
            return (title, Some(time));
        }
        (caption, None)
    }
}

impl Art {
    pub(crate) fn apply(&mut self, change: ArtUpdate, painter: &Painter) -> Result<()> {
        match change {
            ArtUpdate::Camera => self.media.open_camera(painter)?,
            ArtUpdate::Graphics => self.reload(painter)?,
            ArtUpdate::ReleaseTheme => {
                self.popup.clear();
                self.theme = None;
            }
            ArtUpdate::ReleaseSources => self.media.clear(),
        }
        Ok(())
    }

    pub fn background(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        choices: &mut crate::assets::Backgrounds,
    ) -> Result<()> {
        self.media.fallback(painter, choices)?;
        self.media.draw_picture(painter, window)
    }

    pub fn webcam(&mut self, painter: &Painter, window: &mut DrawState) -> Result<()> {
        self.media.webcam(painter, window)
    }

    pub(crate) fn reload(&mut self, painter: &Painter) -> Result<()> {
        self.theme = Some(graph::playlist_screen_theme(painter)?);
        self.popup.reload(painter)?;
        self.cache.reload(painter)
    }

    pub(super) fn menu(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        frame: &MenuFrame<'_>,
    ) -> Result<()> {
        let theme = self.theme.as_mut().ok_or("Missing playlist theme")?;
        let visible = &frame.layout;
        const TIME_WIDTH: f32 = 0.18;
        const GAP: f32 = 0.025;
        const HEIGHT: f32 = 0.029;
        let right = -visible.x;
        for row in &visible.rows[..visible.count] {
            let (title, time) = frame.columns(row.index);
            let mut width = right - visible.x;
            if let Some(time) = time {
                let label = if row.selected {
                    &mut *theme.time_selected.text
                } else {
                    theme.options.option(painter, time.as_bytes())?
                };
                label.prepare(painter, time.as_bytes())?;
                label
                    .area()
                    .fit_inside(TIME_WIDTH, HEIGHT)
                    .right_at(right)
                    .center(row.y);
                label.draw_simple(painter, window)?;
                width -= TIME_WIDTH + GAP;
            }
            let label = if row.selected {
                &mut *theme.option_selected.text
            } else {
                theme.options.option(painter, title.as_bytes())?
            };
            label.prepare(painter, title.as_bytes())?;
            label
                .area()
                .fit_inside(width, HEIGHT)
                .left_at(visible.x)
                .center(row.y);
            label.draw_simple(painter, window)?;
        }
        self.popup
            .captions(painter, window, frame.captions, frame.selected)
    }

    pub fn covers(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        songs: &Snapshot,
        positions: &Covers,
    ) -> Result<()> {
        for (index, x) in positions.layers() {
            let matrix = display::cover_transform(x, 0.045, 0., -0.);
            let entry = songs.items().get(index).ok_or("Missing playlist song")?;
            self.cache
                .queued(painter, window, &entry.song.read(), &matrix)?;
        }
        Ok(())
    }
}
