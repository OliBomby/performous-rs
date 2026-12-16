//! Cover art shared by the song browser and the playlist. Each screen keeps
//! its own cache and reloads the four fallback images with the theme.
use super::{
    Artwork, cover_art,
    ffi::{Chart, CoverArt, DrawState, Layout, Matrix, Painter},
};
use crate::graph::Image;
use crate::library::Song;
use crate::{
    display::{self, ffi::Layer},
    graph::{self, ffi::SongsTheme},
    menu::Popup,
};

pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct BrowserArt {
    pub(super) settings: std::cell::OnceCell<super::paint::FrameSettings>,
    pub(super) preview: Song,
    pub(super) media: graph::Media,
    pub(super) theme: Option<SongsTheme>,
    pub(super) popup: Popup,
    pub(super) default: Image,
    pub(super) ground: Image,
    pub(super) covers: CoverCache,
    pub(super) instruments: Image,
}

impl Default for BrowserArt {
    fn default() -> Self {
        Self {
            settings: Default::default(),
            preview: Song::default(),
            media: graph::Media::default(),
            theme: None,
            popup: Popup::default(),
            default: Image::default(),
            ground: Image::default(),
            covers: CoverCache::default(),
            instruments: Image::default(),
        }
    }
}

pub fn browser_art() -> Box<BrowserArt> {
    Box::default()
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

    #[cfg(feature = "native-tests")]
    pub(super) fn replace_copy(&mut self, song: Box<Song>) {
        self.replace_preview(*song)
    }

    pub fn replace_preview(&mut self, song: Song) {
        self.media.clear();
        self.preview = song;
    }

    pub(super) fn show_preview(&mut self, painter: &Painter) -> Result<()> {
        let Some(chart) = self.preview.read() else {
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
            self.media.open_movie(painter, &chart)?;
        }
        Ok(())
    }

    pub fn close(&mut self, picker: &mut super::Screen) {
        self.covers = CoverCache::default();
        self.popup.clear();
        self.instruments = Image::default();
        self.theme = None;
        self.settings.take();
        self.media.clear();
        self.default = Image::default();
        self.ground = Image::default();
        picker.stop_preview();
        self.preview = Song::default();
    }
}

#[derive(Default)]
pub struct CoverCache {
    files: Artwork,
    loaded: Vec<Image>,
    singing: Image,
    instrument: Image,
    dance: Image,
    band: Image,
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

    pub(crate) fn load(&mut self, painter: &Painter, path: &[u8]) -> Result<&Image> {
        let slot = self.files.slot(path)?;
        if slot >= self.loaded.len() {
            self.loaded.resize_with(slot + 1, Image::default);
        }
        let image = &mut self.loaded[slot];
        if image.is_null() {
            *image = painter.open_image(path)?;
        }
        Ok(image)
    }

    fn image(&mut self, painter: &Painter, song: &Chart) -> Result<&Image> {
        let image = match cover_art(song) {
            CoverArt::Cover => self.load(painter, &song.cover.bytes)?,
            CoverArt::Background => self.load(painter, &song.background.bytes)?,
            CoverArt::Dance => &self.dance,
            CoverArt::Band => &self.band,
            CoverArt::Instrument => &self.instrument,
            CoverArt::Singing => &self.singing,
        };
        if image.is_null() {
            return Err("Missing fallback cover".into());
        }
        Ok(image)
    }

    pub fn queued(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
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
        window: &mut DrawState,
        song: &Chart,
        matrix: &Matrix,
        brightness: f32,
    ) -> Result<()> {
        let image = self.image(painter, song)?;
        let tint = display::diagonal(brightness, brightness, brightness, 1.);
        painter.tinted_model(window, matrix, &tint, |window| {
            let area = carousel_area(painter.area(image));
            painter.place_image(window, image, &area)?;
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
