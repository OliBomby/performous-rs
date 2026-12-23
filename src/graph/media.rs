//! Video and camera textures live on the display thread. Decode workers own
//! the queued pixels until the renderer takes a frame for upload.
mod blur;

use super::types::{Backgrounds, Chart, DrawState, Painter, Texture};
use crate::{
    display::{self, types::Layer},
    playback::VideoReader,
    settings::{Binding, types::Item},
    textures::{
        self, Capture,
        types::{Blend, Layout, Quad, Sizing},
    },
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Movie {
    image: Texture,
    reader: VideoReader,
    stereo: Binding,
    bars: Binding,
    blur: Option<blur::Blur>,
}

struct Camera {
    capture: Box<Capture>,
    image: Texture,
}

#[derive(Default)]
pub struct Media {
    camera: Option<Camera>,
    movie: Option<Movie>,
    pub(crate) picture: super::Image,
}

fn movie_area(aspect: f32, height: f32) -> Layout {
    *textures::layout(aspect).fit_inside(1., height)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BarStyle {
    Black,
    Background,
    Darkened,
    Blurred,
}

impl BarStyle {
    fn from_setting(value: u16) -> Self {
        match value {
            1 => Self::Background,
            2 => Self::Darkened,
            3 => Self::Blurred,
            _ => Self::Black,
        }
    }
}

fn has_bars(area: Layout, height: f32) -> bool {
    area.width < 1. || area.height < height
}

fn movie_bars(area: Layout, height: f32, style: BarStyle) -> Option<[Quad; 2]> {
    let color = match style {
        BarStyle::Background => return None,
        BarStyle::Black => [0., 0., 0., 1.],
        BarStyle::Darkened => [0., 0., 0., 0.75],
        BarStyle::Blurred => [0.25, 0.25, 0.25, 1.],
    };
    let half = 0.5 * height;
    let mut bars = if area.width < 1. {
        [
            textures::solid(-0.5, -half, area.left(), half),
            textures::solid(area.right_edge(), -half, 0.5, half),
        ]
    } else if area.height < height {
        [
            textures::solid(-0.5, -half, 0.5, area.top(height)),
            textures::solid(-0.5, area.bottom_edge(height), 0.5, half),
        ]
    } else {
        return None;
    };
    // Only the blurred copy covers the canvas. Map the two visible
    // strips into that copy so the sharp center incurs no extra draw.
    let mut cover = area;
    if style == BarStyle::Blurred {
        cover.resize(Sizing::Outside, 1., height);
    }
    for bar in &mut bars {
        for vertex in &mut bar.vertices {
            vertex.color = color;
            if style == BarStyle::Blurred {
                vertex.uv = [
                    (vertex.position[0] - cover.left()) / cover.width,
                    (vertex.position[1] - cover.top(height)) / cover.height,
                ];
            }
        }
    }
    Some(bars)
}

#[test]
fn movies_fit_the_canvas_with_black_bars_only_outside_the_frame() {
    let height = 9. / 16.;
    let narrow = movie_area(4. / 3., height);
    assert_eq!((narrow.width, narrow.height), (0.75, height));
    let [left, right] = movie_bars(narrow, height, BarStyle::from_setting(0)).unwrap();
    let wide = movie_area(2.5, height);
    assert_eq!((wide.width, wide.height), (1., 0.4));
    let [top, bottom] = movie_bars(wide, height, BarStyle::from_setting(0)).unwrap();
    for (bar, start, end) in [
        (left, [-0.5, -0.28125], [-0.375, 0.28125]),
        (right, [0.375, -0.28125], [0.5, 0.28125]),
        (top, [-0.5, -0.28125], [0.5, -0.2]),
        (bottom, [-0.5, 0.2], [0.5, 0.28125]),
    ] {
        assert_eq!(bar.vertices[0].position[..2], start);
        assert_eq!(bar.vertices[3].position[..2], end);
        assert!(bar.vertices.iter().all(|v| v.color == [0., 0., 0., 1.]));
    }
    assert!(movie_bars(movie_area(16. / 9., height), height, BarStyle::Black).is_none());
    assert!(movie_bars(movie_area(4. / 3., 0.75), 0.75, BarStyle::Black).is_none());
}

#[test]
fn both_bar_orientations_can_reveal_or_dim_the_background() {
    let height = 9. / 16.;
    for aspect in [4. / 3., 2.5] {
        let area = movie_area(aspect, height);
        assert!(movie_bars(area, height, BarStyle::from_setting(1)).is_none());
        for bar in movie_bars(area, height, BarStyle::from_setting(2)).unwrap() {
            assert!(bar.vertices.iter().all(|v| v.color == [0., 0., 0., 0.75]));
        }
    }
}

#[test]
fn blurred_bars_sample_the_edges_of_one_centered_video() {
    let height = 9. / 16.;
    for aspect in [4. / 3., 2.5] {
        let area = movie_area(aspect, height);
        let [first, last] = movie_bars(area, height, BarStyle::from_setting(3)).unwrap();
        let axis = usize::from(aspect > 2.);
        let start = first.vertices[0].uv;
        let end = last.vertices[3].uv;
        assert_eq!(start[axis], 0.);
        assert_eq!(end[axis], 1.);
        assert!(start[1 - axis] > 0. && end[1 - axis] < 1.);
        assert!((start[1 - axis] + end[1 - axis] - 1.).abs() < 1e-6);
        assert!(first.vertices[3].uv[axis] < last.vertices[0].uv[axis]);
        assert_eq!(first.vertices[0].color, [0.25, 0.25, 0.25, 1.]);
    }
    assert!(movie_bars(movie_area(16. / 9., height), height, BarStyle::Blurred).is_none());
}

impl Movie {
    fn levels(&self, painter: &Painter, width: u32, area: Layout) -> Result<u8> {
        Ok(textures::video_levels(
            width,
            painter.screen_width() * area.width,
            self.stereo.get().flag()?,
        ))
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        // Interrupt video before waiting for a camera read or deleting GL
        // textures. The reader still joins its worker before leaving the screen.
        if let Some(movie) = &mut self.movie {
            movie.reader.cancel();
        }
    }
}

impl Media {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn open_movie(&mut self, painter: &Painter, chart: &Chart) -> Result<()> {
        let reader = VideoReader::from_chart(chart)?;
        self.movie = Some(Movie {
            image: painter.blank_texture(),
            reader,
            stereo: painter.settings().setting("graphic/stereo3d"),
            bars: painter.settings().setting("graphic/video_bars"),
            blur: None,
        });
        Ok(())
    }

    pub(crate) fn has_movie(&self) -> bool {
        self.movie.is_some()
    }

    pub fn prepare(&mut self, painter: &Painter, time: f64) -> Result<()> {
        let Some(movie) = &mut self.movie else {
            return Ok(());
        };
        let frame = movie.reader.frames().take(time);
        if !frame.pixels.is_empty() {
            let height = painter.screen_height();
            let area = movie_area(frame.aspect, height);
            let blur = has_bars(area, height)
                && BarStyle::from_setting(movie.bars.get().count()?) == BarStyle::Blurred;
            let levels = movie.levels(painter, frame.width, area)?;
            let uploaded = movie.image.upload(&frame, false, levels)?;
            if uploaded {
                if blur {
                    let cached = movie.blur.get_or_insert_with(|| blur::Blur::new(painter));
                    if !cached.update(&frame)? {
                        movie.blur = None;
                    }
                } else {
                    movie.blur = None;
                }
            }
            movie.reader.finish_upload(frame, uploaded);
        }
        Ok(())
    }

    /// Draw the stage picture together with its movie when no camera layer
    /// separates them. The browser supplies a fallback for missing artwork.
    pub(crate) fn draw_movie(
        &mut self,
        painter: &Painter,
        window: &mut DrawState,
        time: f64,
        preview: Option<&Texture>,
    ) -> Result<()> {
        let movie = self.movie.as_mut().ok_or("Missing video")?;
        let alpha = movie.reader.opacity(time);
        let image = &movie.image;
        let storage = image.storage();
        let height = painter.screen_height();
        let area = movie_area(storage.area.aspect, height);
        let mut style = BarStyle::from_setting(movie.bars.get().count()?);
        // A paused resize can expose bars before another frame is decoded.
        if style == BarStyle::Blurred && movie.blur.is_none() {
            style = BarStyle::Darkened;
        }
        let show_background =
            matches!(style, BarStyle::Background | BarStyle::Darkened) && has_bars(area, height);
        let backdrop = if self.camera.is_some() {
            None
        } else if show_background {
            self.picture
                .as_ref()
                .filter(|image| !image.storage().empty())
                .or(preview)
        } else {
            preview.or(self.picture.as_ref())
        };
        // Fades and tints need the picture beneath the video as well.
        if let Some(backdrop) = backdrop
            && (show_background
                || storage.empty()
                || alpha != 1.
                || window.layers.current.color.values != display::diagonal(1., 1., 1., 1.).values)
        {
            let mut bg = painter.area(backdrop);
            if show_background && bg.aspect > 0. {
                bg.resize(Sizing::Outside, 1., height);
            }
            painter.image_at(window, backdrop, &bg)?;
        }
        if alpha != 0. && !storage.empty() {
            // A window resize can expose a different mip level even while paused.
            let count = movie.levels(painter, storage.width, area)?;
            image.ensure_levels(count);
            let draw = |window: &mut DrawState| -> Result<()> {
                if let Some(bars) = movie_bars(area, height, style) {
                    painter.blend(window, Blend::Alpha);
                    for bar in bars {
                        if let Some(blur) = &movie.blur
                            && style == BarStyle::Blurred
                        {
                            painter.paint_quad(window, &blur.image, &bar)?;
                        } else {
                            painter.solid_strip(window, &bar.vertices)?;
                        }
                    }
                }
                painter.image_at(window, image, &area)?;
                Ok(())
            };
            if alpha == 1. {
                draw(window)?;
            } else {
                painter.alpha(window, alpha, draw)?;
            }
        }
        Ok(())
    }

    pub(crate) fn has_camera(&self) -> bool {
        self.camera.is_some()
    }

    pub fn open_camera(&mut self, painter: &Painter) -> Result<()> {
        if self.camera.is_none() {
            let id = painter.settings().read("graphic/webcamid", Item::count)?;
            let image = painter.blank_texture();
            let capture = textures::open_camera(i32::from(id), true)?;
            self.camera = Some(Camera { capture, image });
        }
        Ok(())
    }

    pub(crate) fn pause_camera(&self, paused: bool) {
        if let Some(camera) = &self.camera {
            camera.capture.frames().pause(paused);
        }
    }

    pub(crate) fn webcam(&mut self, painter: &Painter, window: &mut DrawState) -> Result<()> {
        if self.has_camera() && painter.settings().read("graphic/webcam", Item::flag)? {
            self.draw_camera(painter, window)?;
        }
        Ok(())
    }

    fn draw_camera(&mut self, painter: &Painter, window: &mut DrawState) -> Result<()> {
        let Some(camera) = &self.camera else {
            return Ok(());
        };
        let frames = camera.capture.frames();
        let Some(frame) = frames.take_running() else {
            return Ok(());
        };
        if frame.width != 0 {
            camera.image.upload(&frame, false, 4)?;
            frames.recycle(frame.pixels);
        }
        let mirror = display::scale(-1., 1., 1.);
        painter.transformed(window, Layer::Model, &mirror, |window| {
            painter.image_at(window, &camera.image, &painter.area(&camera.image))
        })?;
        Ok(())
    }

    pub(crate) fn has_picture(&self) -> bool {
        !self.picture.is_null()
    }

    pub(crate) fn picture_aspect(&self, painter: &Painter) -> f32 {
        self.picture
            .as_ref()
            .map_or(0., |image| painter.area(image).aspect)
    }

    pub(crate) fn load_picture(&mut self, painter: &Painter, file: &[u8]) -> Result<()> {
        if !file.is_empty() {
            self.picture = painter.open_image(file)?;
        }
        Ok(())
    }

    pub fn fallback(&mut self, painter: &Painter, choices: &mut Backgrounds) -> Result<()> {
        if !self.has_picture() || self.picture.storage().empty() {
            self.load_picture(painter, choices.random())?;
        }
        Ok(())
    }

    pub(crate) fn draw_picture(&self, painter: &Painter, window: &mut DrawState) -> Result<()> {
        if let Some(image) = self.picture.as_ref() {
            painter.image_at(window, image, &painter.area(image))?;
        }
        Ok(())
    }
}
