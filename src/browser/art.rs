//! Cover art shared by the song browser and the playlist. Each screen keeps
//! its own cache and reloads the four fallback images with the theme.
use super::{
    Artwork, cover_art,
    ffi::{Chart, CoverArt, Layout, Matrix, Painter, Texture, Window},
};
use crate::{
    display::{self, ffi::Layer},
    graph::{self, ffi::SongsTheme},
    menu::Popup,
};
use cxx::SharedPtr;
use std::pin::Pin;

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct BrowserArt {
    pub(super) preview: SharedPtr<Chart>,
    pub(super) media: graph::Media,
    pub(super) theme: Option<SongsTheme>,
    pub(super) popup: Popup,
    pub(super) default: SharedPtr<Texture>,
    pub(super) ground: SharedPtr<Texture>,
    pub(super) covers: CoverCache,
    pub(super) instruments: SharedPtr<Texture>,
}

pub fn browser_art() -> Box<BrowserArt> {
    Box::new(BrowserArt {
        preview: SharedPtr::null(),
        media: graph::Media::default(),
        theme: None,
        popup: Popup::default(),
        default: SharedPtr::null(),
        ground: SharedPtr::null(),
        covers: CoverCache::default(),
        instruments: SharedPtr::null(),
    })
}

impl BrowserArt {
    pub fn reload(&mut self, painter: &Painter) -> Result<()> {
        self.theme = Some(graph::songs_theme(painter)?);
        self.popup.reload(painter)?;
        self.default = painter.image("songs_bg_default.svg")?;
        self.ground = painter.image("songs_bg_ground.svg")?;
        self.covers.reload(painter)?;
        self.instruments = painter.image("instruments.svg")?;
        Ok(())
    }

    pub fn replace_preview(&mut self, song: SharedPtr<Chart>) {
        self.media.clear();
        self.preview = song;
    }

    pub(super) fn show_preview(&mut self, painter: &Painter) -> Result<()> {
        let Some(chart) = self.preview.as_ref() else {
            return Ok(());
        };

        // A missing background is optional. Movie open errors are reported
        // through the normal frame error handler.
        let _ = self.media.load_picture(painter, chart.preview_background());
        if !chart.video.bytes.is_empty()
            && painter
                .settings()
                .read("graphic/video", crate::settings::ffi::Item::flag)?
        {
            self.media.open_movie(painter, chart)?;
        }
        Ok(())
    }

    pub fn close(&mut self, picker: &mut super::Screen) {
        self.covers = CoverCache::default();
        self.popup.clear();
        self.instruments = SharedPtr::null();
        self.theme = None;
        self.media.clear();
        self.default = SharedPtr::null();
        self.ground = SharedPtr::null();
        picker.stop_preview();
        self.preview = SharedPtr::null();
    }
}

pub struct CoverCache {
    files: Artwork,
    loaded: Vec<SharedPtr<Texture>>,
    singing: SharedPtr<Texture>,
    instrument: SharedPtr<Texture>,
    dance: SharedPtr<Texture>,
    band: SharedPtr<Texture>,
}

impl Default for CoverCache {
    fn default() -> Self {
        Self {
            files: Artwork::default(),
            loaded: Vec::new(),
            singing: SharedPtr::null(),
            instrument: SharedPtr::null(),
            dance: SharedPtr::null(),
            band: SharedPtr::null(),
        }
    }
}

fn carousel_area(mut area: Layout) -> Layout {
    area.middle(0.)
        .screen_center(0.)
        .bottom_at(0.)
        .fit_inside(0.17, 0.17);
    area
}

fn queue_area(mut area: Layout) -> Layout {
    area.middle(0.).screen_bottom(-0.06).fit_inside(0.08, 0.08);
    area
}

impl CoverCache {
    pub fn reload(&mut self, painter: &Painter) -> Result<()> {
        self.singing = painter.image("no_cover.svg")?;
        self.instrument = painter.image("instrument_cover.svg")?;
        self.band = painter.image("band_cover.svg")?;
        self.dance = painter.image("dance_cover.svg")?;
        Ok(())
    }

    pub(crate) fn load(&mut self, painter: &Painter, path: &[u8]) -> Result<&SharedPtr<Texture>> {
        let slot = self.files.slot(path)?;
        if slot >= self.loaded.len() {
            self.loaded.resize_with(slot + 1, SharedPtr::null);
        }
        let image = &mut self.loaded[slot];
        if image.is_null() {
            *image = painter.open_image(path)?;
        }
        Ok(image)
    }

    fn image(&mut self, painter: &Painter, song: &Chart) -> Result<&SharedPtr<Texture>> {
        let image = match cover_art(song) {
            CoverArt::Cover => self.load(painter, &song.cover.bytes)?,
            CoverArt::Background => self.load(painter, &song.background.bytes)?,
            CoverArt::Dance => &self.dance,
            CoverArt::Band => &self.band,
            CoverArt::Instrument => &self.instrument,
            _ => &self.singing,
        };
        if image.is_null() {
            return Err("Missing fallback cover".into());
        }
        Ok(image)
    }

    pub fn queued(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        song: &Chart,
        matrix: &Matrix,
    ) -> Result<()> {
        let image = self.image(painter, song)?;
        painter.transformed(window, Layer::Model, matrix, |window| {
            let area = queue_area(painter.area(image));
            painter.place_image(window, image, &area)
        })?;
        Ok(())
    }

    pub(super) fn carousel(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        song: &Chart,
        matrix: &Matrix,
        brightness: f32,
    ) -> Result<()> {
        let image = self.image(painter, song)?;
        let tint = display::diagonal(brightness, brightness, brightness, 1.);
        painter.tinted_model(window, matrix, &tint, |mut window| {
            let area = carousel_area(painter.area(image));
            painter.place_image(window.as_mut(), image, &area)?;
            let mirror = display::scale(1., -1., 1.);
            let fade = display::diagonal(0.4, 0.4, 0.4, 0.4);
            painter.tinted_model(window, &mirror, &fade, |window| {
                painter.image_at(window, image, &area)
            })
        })?;
        Ok(())
    }
}

#[test]
fn queued_art_is_bottom_aligned_even_after_appearing_in_the_carousel() {
    let area = crate::textures::layout(2.);
    let visible = carousel_area(area);
    let queued = queue_area(visible);
    assert_eq!((visible.width, visible.height), (0.17, 0.085));
    assert_eq!((queued.width, queued.height), (0.08, 0.04));
    assert_eq!(visible.bottom_edge(0.6), 0.);
    assert_eq!(queued.bottom_edge(0.6), 0.6_f32 / 2. - 0.06);
    assert_eq!(queue_area(area).bottom_edge(0.6), queued.bottom_edge(0.6));
}
