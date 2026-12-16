//! Video and camera textures live on the display thread. Decode workers own
//! the queued pixels until the renderer takes a frame for upload.
use super::ffi::{Backgrounds, Chart, Painter, Texture, Window};
use crate::{
    display::{self, ffi::Layer},
    playback::VideoReader,
    settings::ffi::Item,
    textures::{self, Capture},
};
use cxx::SharedPtr;
use std::pin::Pin;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Movie {
    image: SharedPtr<Texture>,
    reader: VideoReader,
}

struct Camera {
    capture: Box<Capture>,
    image: SharedPtr<Texture>,
}

#[derive(Default)]
pub struct Media {
    camera: Option<Camera>,
    movie: Option<Movie>,
    pub(crate) picture: super::Image,
}

fn levels(painter: &Painter, width: u32) -> Result<u8> {
    let stereo = painter.settings().read("graphic/stereo3d", Item::flag)?;
    Ok(textures::video_levels(
        width,
        painter.screen_width(),
        stereo,
    ))
}

impl Painter {
    pub(super) fn upload_image(
        &self,
        image: &SharedPtr<Texture>,
        frame: &textures::ffi::Raster,
        premultiplied: bool,
        levels: u8,
    ) -> Result<()> {
        let texture = image.as_ref().ok_or("Missing texture upload")?;
        textures::upload_image(self.direct_target(texture), frame, premultiplied, levels)
    }
}

impl Media {
    pub fn clear(&mut self) {
        self.camera = None;
        self.movie = None;
        self.picture = super::Image::default();
    }

    pub fn open_movie(&mut self, painter: &Painter, chart: &Chart) -> Result<()> {
        let reader = VideoReader::from_chart(chart)?;
        self.movie = Some(Movie {
            image: painter.blank_texture()?,
            reader,
        });
        Ok(())
    }

    pub fn has_movie(&self) -> bool {
        self.movie.is_some()
    }

    pub fn prepare(&mut self, painter: &Painter, time: f64) -> Result<()> {
        let Some(movie) = &mut self.movie else {
            return Ok(());
        };
        let frame = movie.reader.frames().take(time);
        if !frame.pixels.is_empty() {
            painter.upload_image(&movie.image, &frame, false, levels(painter, frame.width)?)?;
            // Only a successful upload can affect the fade clock. Recycle the
            // pixel buffer after the last read by OpenGL.
            movie.reader.uploaded(frame);
        }
        Ok(())
    }

    pub fn draw_movie(
        &mut self,
        painter: &Painter,
        window: Pin<&mut Window>,
        time: f64,
    ) -> Result<f32> {
        let movie = self.movie.as_mut().ok_or("Missing video")?;
        let alpha = movie.reader.opacity(time);
        let image = &movie.image;
        let mut storage = painter.storage(image);
        let area = storage.area;
        if alpha != 0. {
            // A window resize can expose a different mip level even while paused.
            let count = levels(painter, storage.width)?;
            if storage.extend_levels(count) {
                painter.ensure_levels(image, storage.levels)?;
            }
            painter.alpha(window, alpha, |window| {
                painter.image_at(window, image, &area)
            })?;
        }
        Ok(area.aspect)
    }

    pub fn has_camera(&self) -> bool {
        self.camera.is_some()
    }

    pub fn open_camera(&mut self, painter: &Painter) -> Result<()> {
        if self.camera.is_none() {
            let id = painter.settings().read("graphic/webcamid", Item::count)?;
            let image = painter.blank_texture()?;
            let capture = textures::open_camera(i32::from(id), true)?;
            self.camera = Some(Camera { capture, image });
        }
        Ok(())
    }

    pub fn pause_camera(&self, paused: bool) {
        if let Some(camera) = &self.camera {
            camera.capture.frames().pause(paused);
        }
    }

    pub(crate) fn webcam(&mut self, painter: &Painter, window: Pin<&mut Window>) -> Result<()> {
        if self.has_camera() && painter.settings().read("graphic/webcam", Item::flag)? {
            self.draw_camera(painter, window)?;
        }
        Ok(())
    }

    fn draw_camera(&mut self, painter: &Painter, window: Pin<&mut Window>) -> Result<()> {
        let Some(camera) = &self.camera else {
            return Ok(());
        };
        let frames = camera.capture.frames();
        let Some(frame) = frames.take_running() else {
            return Ok(());
        };
        if frame.width != 0 {
            painter.upload_image(&camera.image, &frame, false, 4)?;
            frames.recycle(frame.pixels);
        }
        let mirror = display::scale(-1., 1., 1.);
        painter.transformed(window, Layer::Model, &mirror, |window| {
            painter.image_at(window, &camera.image, &painter.area(&camera.image))
        })?;
        Ok(())
    }

    pub fn has_picture(&self) -> bool {
        !self.picture.is_null()
    }

    pub fn picture_aspect(&self, painter: &Painter) -> f32 {
        self.picture
            .as_ref()
            .map_or(0., |image| painter.area(image).aspect)
    }

    pub fn load_picture(&mut self, painter: &Painter, file: &[u8]) -> Result<()> {
        if !file.is_empty() {
            self.picture = painter.open_image(file)?;
        }
        Ok(())
    }

    pub fn fallback(&mut self, painter: &Painter, choices: &mut Backgrounds) -> Result<()> {
        if !self.has_picture() || painter.storage(&self.picture).empty() {
            self.load_picture(painter, choices.random()?)?;
        }
        Ok(())
    }

    pub fn draw_picture(&self, painter: &Painter, window: Pin<&mut Window>) -> Result<()> {
        if let Some(image) = self.picture.as_ref() {
            painter.image_at(window, image, &painter.area(image))?;
        }
        Ok(())
    }
}
