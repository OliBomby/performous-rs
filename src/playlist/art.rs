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
    textures::layout,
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

    pub fn reload(&mut self, painter: &Painter) -> Result<()> {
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
        for row in &visible.rows[..visible.count] {
            let bytes = frame.titles[row.index].as_bytes();
            if row.selected {
                theme
                    .option_selected
                    .dimensions
                    .left_at(visible.x)
                    .center(row.y);
                theme.option_selected.draw_bytes(painter, window, bytes)?;
            } else {
                let mut area = layout(0.);
                area.left_at(visible.x).center(row.y);
                theme.options.draw_option(
                    painter,
                    window,
                    bytes,
                    &area,
                    painter.screen_height(),
                )?;
            }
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
            self.cache.queued(
                painter,
                window,
                entry.song.read().as_deref().ok_or("Missing queued song")?,
                &matrix,
            )?;
        }
        Ok(())
    }
}
