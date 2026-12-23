//! A small, reusable texture for the parts of the canvas outside the movie.
use super::{Painter, Result, Texture};
use crate::textures::types::{Format, Raster};

const WIDTH: usize = 32;
const HEIGHT: usize = 18;
const ROW: usize = WIDTH * 3;

pub(super) struct Blur {
    pub image: Texture,
    pixels: Raster,
}

impl Blur {
    pub fn new(painter: &Painter) -> Self {
        Self {
            image: painter.blank_texture(),
            pixels: Raster {
                width: WIDTH as u32,
                height: HEIGHT as u32,
                format: Format::Rgb,
                pixels: vec![0; ROW * HEIGHT],
                ..Raster::default()
            },
        }
    }

    pub fn update(&mut self, frame: &Raster) -> Result<bool> {
        self.pixels.aspect = frame.aspect;
        thumbnail(frame, &mut self.pixels.pixels);
        self.image.upload(&self.pixels, false, 0)
    }
}

// A separable five-tap binomial filter with clamped edges.
fn smooth(i: usize, last: usize, sample: impl Fn(usize) -> u16) -> u16 {
    (sample(i.saturating_sub(2))
        + 4 * sample(i.saturating_sub(1))
        + 6 * sample(i)
        + 4 * sample((i + 1).min(last))
        + sample((i + 2).min(last))
        + 8)
        / 16
}

fn thumbnail(frame: &Raster, output: &mut [u8]) {
    // Movie uploads have already validated the padded RGB24 rows. Sample
    // a fixed 4x4 grid per texel, independent of the decoder resolution.
    let width = frame.width as usize;
    let height = frame.height as usize;
    let mut sums = [[0u16; ROW]; HEIGHT];
    for y in 0..HEIGHT * 4 {
        let sy = (2 * y + 1) * height / (HEIGHT * 8);
        let src = &frame.pixels[sy * width * 3..];
        let row = &mut sums[y / 4];
        for x in 0..WIDTH * 4 {
            let sx = (2 * x + 1) * width / (WIDTH * 8);
            for c in 0..3 {
                row[x / 4 * 3 + c] += u16::from(src[sx * 3 + c]);
            }
        }
    }

    // Keep the 16-sample sums until the last pass. Even a white pixel
    // fits in u16 after weighting (255 * 16 * 16).
    for row in &mut sums {
        let src = *row;
        for (i, value) in row.iter_mut().enumerate() {
            *value = smooth(i / 3, WIDTH - 1, |x| src[3 * x + i % 3]);
        }
    }
    for (y, row) in output.as_chunks_mut::<ROW>().0.iter_mut().enumerate() {
        for (i, value) in row.iter_mut().enumerate() {
            *value = ((smooth(y, HEIGHT - 1, |sy| sums[sy][i]) + 8) / 16) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny_frames_preserve_colour_and_replace_the_previous_frame() {
        let mut frame = crate::playback::rgb_frame(16, 1, 0.).unwrap();
        let mut pixels = [0; ROW * HEIGHT];
        for color in [[255, 255, 255], [3, 91, 187]] {
            for pixel in frame.pixels.as_chunks_mut::<3>().0 {
                pixel.copy_from_slice(&color);
            }
            thumbnail(&frame, &mut pixels);
            assert!(pixels.as_chunks::<3>().0.iter().all(|p| *p == color));
        }
    }

    #[test]
    fn horizontal_and_vertical_edges_fade_without_bleeding_between_channels() {
        let mut frame = crate::playback::rgb_frame(128, 72, 0.).unwrap();
        for (i, pixel) in frame.pixels.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            pixel[0] = if i % 128 < 64 { 255 } else { 0 };
            pixel[2] = if i / 128 < 36 { 255 } else { 0 };
        }
        let mut pixels = [0; ROW * HEIGHT];
        thumbnail(&frame, &mut pixels);
        assert_eq!(&pixels[..3], &[255, 0, 255]);
        assert_eq!(&pixels[pixels.len() - 3..], &[0, 0, 0]);
        let center = HEIGHT / 2 * ROW + WIDTH / 2 * 3;
        assert_eq!(&pixels[center..center + 3], &[80, 0, 80]);
    }
}
