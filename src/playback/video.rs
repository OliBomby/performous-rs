//! Single decoder, single renderer. A seek or shutdown cancels a blocked
//! producer, including a decoder that is sleeping at the end of the stream.
use super::ffi::{Action, Request};
use crate::{
    animation::Animation,
    textures::ffi::{Format, Raster},
};
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};

const MAX_FRAMES: usize = 20;
const MAX_BYTES: usize = 512 * 1024 * 1024;
const MAX_DIMENSION: i32 = crate::image::MAX_DIMENSION as i32;

pub fn rgb_frame(width: i32, height: i32, timestamp: f64) -> Result<Raster, &'static str> {
    rgb_buffer(width, height, timestamp, Vec::new())
}

fn rgb_buffer(
    width: i32,
    height: i32,
    timestamp: f64,
    mut pixels: Vec<u8>,
) -> Result<Raster, &'static str> {
    if !(1..=MAX_DIMENSION).contains(&width) || !(1..=MAX_DIMENSION).contains(&height) {
        return Err("Invalid video dimensions");
    }
    if !timestamp.is_finite() {
        return Err("Invalid video timestamp");
    }
    // Preserve the texture's padded aspect ratio and 16-pixel row alignment.
    let active = width as usize * 3;
    let width = (width as u32).next_multiple_of(16);
    let height = height as u32;
    let size = width as usize * height as usize * 3;
    if size > MAX_BYTES {
        return Err("Video frame too large");
    }
    // Allow room for the converter's last SIMD store past the last pixel.
    if pixels.len() != size + 64 {
        pixels = Vec::new();
        pixels
            .try_reserve_exact(size + 64)
            .map_err(|_| "Cannot allocate video frame")?;
        pixels.resize(size + 64, 0);
    } else {
        // The converter overwrites the active area. Preserve zero padding
        // even when a new frame is narrower but has the same stride.
        let stride = width as usize * 3;
        if active < stride {
            for row in pixels[..size].chunks_exact_mut(stride) {
                row[active..].fill(0);
            }
        }
        pixels[size..].fill(0);
    }
    Ok(Raster {
        ticket: 0,
        format: Format::Rgb,
        aspect: width as f32 / height as f32,
        timestamp,
        width,
        height,
        pixels,
    })
}

#[derive(Default)]
struct State {
    frames: VecDeque<Raster>,
    spares: Vec<Vec<u8>>,
    spare_bytes: usize,
    eof: bool,
    bytes: usize,
    position: f64,
    seek: bool,
    quit: bool,
}

impl State {
    fn pop(&mut self) -> Option<Raster> {
        let frame = self.frames.pop_front()?;
        self.bytes -= frame.pixels.len();
        Some(frame)
    }

    fn spare(&mut self) -> Option<Vec<u8>> {
        let pixels = self.spares.pop()?;
        self.spare_bytes -= pixels.len();
        Some(pixels)
    }

    fn keep(&mut self, pixels: Vec<u8>) {
        // Keep at most a queue and one in-flight upload. Reuse must never
        // reduce the space available for frames waiting to be presented.
        if !pixels.is_empty()
            && self.frames.len() + self.spares.len() <= MAX_FRAMES
            && self.bytes + self.spare_bytes + pixels.len() <= MAX_BYTES
        {
            self.spare_bytes += pixels.len();
            self.spares.push(pixels);
        }
    }

    fn discard(&mut self) {
        if let Some(frame) = self.pop() {
            self.keep(frame.pixels);
        }
    }

    fn enqueue(&mut self, frame: Raster) {
        self.bytes += frame.pixels.len();
        self.frames.push_back(frame);
        while self.bytes + self.spare_bytes > MAX_BYTES
            || self.frames.len() + self.spares.len() > MAX_FRAMES + 1
        {
            if self.spare().is_none() {
                break;
            }
        }
    }
}

pub struct Video {
    gap: f64,
    state: Mutex<State>,
    changed: Condvar,
}

pub fn video_queue(gap: f64) -> Box<Video> {
    Box::new(Video {
        gap,
        state: Mutex::default(),
        changed: Condvar::new(),
    })
}

impl Video {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn stop(&self) {
        self.lock().quit = true;
        self.changed.notify_all();
    }

    pub fn request(&self, eof: bool) -> Request {
        let mut state = self.lock();
        while eof && !state.quit && !state.seek {
            // The final uploads can still return large buffers long after
            // decoding ends. Release them here, outside the queue lock, and
            // keep sleeping until a seek, shutdown or another upload.
            state.eof = true;
            if let Some(pixels) = state.spare() {
                drop(state);
                drop(pixels);
                state = self.lock();
            } else {
                state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        }
        let action = if state.quit {
            Action::Stop
        } else if state.seek {
            state.seek = false;
            state.eof = false;
            while !state.frames.is_empty() {
                state.discard();
            }
            Action::Seek
        } else {
            Action::Decode
        };
        Request {
            action,
            seconds: state.position,
        }
    }

    pub fn push(&self, frame: Raster) {
        let size = frame.pixels.len();
        let mut state = self
            .changed
            .wait_while(self.lock(), |s| {
                !s.quit
                    && !s.seek
                    && (s.frames.len() >= MAX_FRAMES
                        || (!s.frames.is_empty() && s.bytes.saturating_add(size) > MAX_BYTES))
            })
            .unwrap_or_else(|e| e.into_inner());
        if !state.quit && !state.seek {
            state.enqueue(frame);
        }
    }

    pub fn take(&self, time: f64) -> Raster {
        let position = time + self.gap;
        if !position.is_finite() {
            return Raster::default();
        }
        let mut s = self.lock();
        // The song countdown and negative video gaps precede the stream.
        // Leave the first frame queued until the actual presentation time.
        let cursor = position.max(0.0);
        s.seek |= cursor > s.position + 4.0 || cursor < s.position;
        s.position = cursor;
        if s.seek {
            self.changed.notify_one();
        }
        if s.seek || position < 0.0 {
            return Raster::default();
        }
        // At an exact timestamp the previous frame is still eligible. Keep
        // the strict comparison used by the desktop renderer, including EOF.
        while s
            .frames
            .get(1)
            .is_some_and(|next| next.timestamp < position)
        {
            s.discard();
        }
        if s.frames.front().is_some_and(|f| f.timestamp <= position) {
            if !s.eof || !s.spares.is_empty() {
                self.changed.notify_one();
            }
            return s.pop().unwrap_or_default();
        }
        Raster::default()
    }

    // A backward keyframe seek may land seconds before the preview. Decode
    // dependencies, but avoid RGB conversion outside the visible interval.
    pub(super) fn acquire(
        &self,
        width: i32,
        height: i32,
        timestamp: f64,
    ) -> Result<Option<Raster>, &'static str> {
        let spare = {
            let mut state = self.lock();
            if state.quit || state.seek || timestamp < state.position - 0.4 {
                return Ok(None);
            }
            state.spare().unwrap_or_default()
        };
        rgb_buffer(width, height, timestamp, spare).map(Some)
    }

    pub(super) fn recycle(&self, pixels: Vec<u8>) {
        let mut state = self.lock();
        state.keep(pixels);
        if state.eof && !state.spares.is_empty() {
            self.changed.notify_one();
        }
    }

    pub fn fade_target(&self, time: f64, texture_time: f64) -> f32 {
        if (texture_time - (time + self.gap)).abs() < 0.4 {
            1.2
        } else {
            -0.5
        }
    }
}

/// Render-thread state. Only a successful texture upload replaces the
/// timestamp used for fading. Seeking may leave the old texture visible.
pub(super) struct Picture {
    pub timestamp: f64,
    alpha: Animation,
}

impl Picture {
    pub fn new() -> Self {
        Self {
            timestamp: 0.0,
            alpha: Animation::new(-0.5, 1.5),
        }
    }

    pub fn opacity(&mut self, frames: &Video, time: f64) -> f32 {
        self.alpha.target = f64::from(frames.fade_target(time, self.timestamp));
        self.alpha.get().clamp(0.0, 1.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::WALL;

    #[test]
    fn skipping_and_seeking_reuse_frames_without_exposing_old_images() {
        let queue = video_queue(0.);
        let mut buffers = Vec::new();
        for index in 0..MAX_FRAMES {
            let mut frame = queue.acquire(32, 2, index as f64 / 25.).unwrap().unwrap();
            frame.pixels.fill(42);
            buffers.push(frame.pixels.as_ptr());
            queue.push(frame);
        }
        let visible = queue.take(0.39);
        assert_eq!(visible.timestamp, 0.36);
        queue.recycle(visible.pixels);
        assert!(queue.take(9.).pixels.is_empty());
        assert_eq!(queue.request(false).action, Action::Seek);
        assert!(queue.take(9.).pixels.is_empty());
        let next: Vec<_> = (0..MAX_FRAMES)
            .map(|_| queue.acquire(32, 2, 9.).unwrap().unwrap())
            .collect();
        assert!(next.iter().all(|frame| frame.pixels[0] == 42));
        assert!(
            next.iter()
                .all(|frame| buffers.contains(&frame.pixels.as_ptr()))
        );
        assert_eq!(queue.lock().bytes, 0);
    }

    #[test]
    fn presentation_takes_precedence_over_recycled_memory() {
        let mut state = State::default();
        for _ in 0..MAX_FRAMES + 2 {
            state.keep(vec![0; 8]);
        }
        assert_eq!(state.spares.len(), MAX_FRAMES + 1);
        state.enqueue(rgb_frame(1, 1, 0.).unwrap());
        assert_eq!(state.spare_bytes, MAX_FRAMES * 8);
        state.bytes = MAX_BYTES - 120;
        state.enqueue(rgb_frame(1, 1, 0.).unwrap());
        assert_eq!(state.spare_bytes, 8);
        state.eof = true;
        state.discard();
        assert_eq!(state.bytes + state.spare_bytes, MAX_BYTES);
    }

    #[test]
    fn decoder_releases_the_last_uploads_and_waits_for_a_seek() {
        use std::time::{Duration, Instant};
        let queue = video_queue(0.);
        queue.lock().eof = true;
        queue.recycle(vec![0; 128]);
        assert_eq!(queue.lock().spare_bytes, 128);
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| queue.request(true));
            let deadline = Instant::now() + Duration::from_secs(3);
            let drained = || {
                while queue.lock().spare_bytes != 0 {
                    if Instant::now() >= deadline {
                        return false;
                    }
                    std::thread::yield_now();
                }
                true
            };
            let first = drained();
            queue.recycle(vec![0; 128]);
            let last = drained();
            queue.take(10.);
            assert_eq!(worker.join().unwrap().action, Action::Seek);
            assert!(first && last);
        });
    }

    #[test]
    fn reuse_uploaded_pixels_and_clear_padding_after_a_width_change() {
        let queue = video_queue(0.);
        let mut frame = queue.acquire(32, 2, 0.).unwrap().unwrap();
        frame.pixels.fill(42);
        let allocation = frame.pixels.as_ptr();
        queue.recycle(frame.pixels);
        queue.take(2.);
        assert!(queue.acquire(17, 2, 1.).unwrap().is_none());
        let next = queue.acquire(17, 2, 2.).unwrap().unwrap();
        assert_eq!(next.pixels.as_ptr(), allocation);
        assert!(next.pixels[51..96].iter().all(|&b| b == 0));
        assert!(next.pixels[147..].iter().all(|&b| b == 0));
        queue.recycle(next.pixels);
        let smaller = queue.acquire(2, 1, 3.).unwrap().unwrap();
        assert_eq!(smaller.pixels.len(), 16 * 3 + 64);
        queue.stop();
        assert!(queue.acquire(2, 1, 4.).unwrap().is_none());
    }

    #[test]
    fn only_uploaded_frames_change_the_video_fade() {
        WALL.set(0);
        let queue = video_queue(0.25);
        let mut picture = Picture::new();
        queue.push(rgb_frame(17, 9, 2.0).unwrap());
        let next = queue.take(1.75);
        assert_eq!(next.format, Format::Rgb);
        assert_eq!(next.aspect, 32.0 / 9.0);
        WALL.set(1_000_000_000);
        assert_eq!(picture.opacity(&queue, 1.75), 0.0);
        picture.timestamp = next.timestamp;
        WALL.set(1_500_000_000);
        assert_eq!(picture.opacity(&queue, 1.75), 0.25);
        WALL.set(2_000_000_000);
        assert_eq!(picture.opacity(&queue, 1.75), 1.0);
        WALL.set(2_500_000_000);
        assert_eq!(picture.opacity(&queue, 2.25), 0.25);
        WALL.set(3_000_000_000);
        assert_eq!(picture.opacity(&queue, 2.25), 0.0);
    }
}
