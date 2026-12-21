//! The latest camera frame wins. The capture thread and renderer exchange
//! owned buffers so that neither retains a view into the other's pixels.
use super::{Format, Raster, resize_pixels, types::Captured};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Default)]
struct State {
    running: bool,
    shutdown: bool,
    latest: Raster,
    generation: u64,
    // At most one frame each is being read, waiting for draw or uploading.
    // Keep the other two allocations available for the next capture.
    spares: [Vec<u8>; 2],
}

impl State {
    fn recycle(&mut self, pixels: Vec<u8>) -> Vec<u8> {
        if self.shutdown || pixels.is_empty() {
            return pixels;
        }
        self.spares.swap(0, 1);
        std::mem::replace(&mut self.spares[0], pixels)
    }

    fn take(&mut self) -> Raster {
        std::mem::take(&mut self.latest)
    }
}

#[derive(Default)]
pub struct Camera {
    state: Mutex<State>,
    wake: Condvar,
}

pub fn camera() -> Box<Camera> {
    Box::default()
}

impl Camera {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn pause(&self, paused: bool) {
        let mut state = self.lock();
        state.running = !paused && !state.shutdown;
        state.generation = state.generation.wrapping_add(1);
        let old = state.take();
        let _evicted = state.recycle(old.pixels);
        drop(state);
    }

    pub(super) fn capture_generation(&self) -> Option<u64> {
        let state = self.lock();
        state.running.then_some(state.generation)
    }

    pub fn running(&self) -> bool {
        self.lock().running
    }

    pub fn submit(
        &self,
        width: u32,
        height: u32,
        stride: usize,
        pixels: &[u8],
    ) -> Result<(), &'static str> {
        self.submit_frame(
            None,
            Captured {
                width,
                height,
                stride,
                pixels,
            },
        )
    }

    pub(super) fn submit_frame(
        &self,
        expected: Option<u64>,
        frame: Captured<'_>,
    ) -> Result<(), &'static str> {
        let Captured {
            width,
            height,
            stride,
            pixels,
        } = frame;
        if width == 0 || height == 0 || width > 16384 || height > 16384 {
            return Err("Invalid webcam frame dimensions");
        }
        let row = width as usize * 3;
        let rows = height as usize;
        if stride < row || pixels.len() < row || (pixels.len() - row) / stride < rows - 1 {
            return Err("Truncated webcam frame");
        }
        let (generation, mut dst) = {
            let mut state = self.lock();
            if !state.running || expected.is_some_and(|id| id != state.generation) {
                return Ok(());
            }
            state.generation = state.generation.wrapping_add(1);
            let dst = std::mem::take(&mut state.spares[0]);
            state.spares.swap(0, 1);
            (state.generation, dst)
        };

        // Keep the last complete frame drawable during allocation and copy.
        // OpenGL uses four-byte row alignment even for three-channel data.
        let pitch = row.next_multiple_of(4);
        resize_pixels(&mut dst, pitch * rows)?;
        if stride == row && pitch == row {
            dst.copy_from_slice(&pixels[..row * rows]);
        } else {
            for y in 0..rows {
                dst[y * pitch..y * pitch + row]
                    .copy_from_slice(&pixels[y * stride..y * stride + row]);
            }
        }
        let image = Raster {
            width,
            height,
            aspect: width as f32 / height as f32,
            pixels: dst,
            format: Format::Bgr,
            ..Default::default()
        };
        let _evicted = {
            let mut state = self.lock();
            // Pause, shutdown or a newer submission supersedes this copy.
            let old = if state.running && state.generation == generation {
                std::mem::replace(&mut state.latest, image)
            } else {
                image
            };
            state.recycle(old.pixels)
        };
        Ok(())
    }

    pub fn take(&self) -> Raster {
        self.lock().take()
    }

    pub(crate) fn take_running(&self) -> Option<Raster> {
        let mut state = self.lock();
        state.running.then(|| state.take())
    }

    pub fn recycle(&self, pixels: Vec<u8>) {
        let _evicted = self.lock().recycle(pixels);
    }

    pub fn sleep(&self) -> bool {
        let state = self.lock();
        let duration = Duration::from_millis(if state.running { 10 } else { 500 });
        let (state, _) = self
            .wake
            .wait_timeout_while(state, duration, |state| !state.shutdown)
            .unwrap_or_else(|e| e.into_inner());
        !state.shutdown
    }

    pub fn shutdown(&self) {
        let mut state = self.lock();
        state.running = false;
        state.shutdown = true;
        let _buffers = (state.take(), std::mem::take(&mut state.spares));
        drop(state);
        self.wake.notify_all();
    }
}

#[test]
fn pause_and_resume_discard_an_outstanding_camera_read() {
    let queue = camera();
    queue.pause(false);
    let read = queue.capture_generation().unwrap();
    queue.pause(true);
    assert!(queue.take_running().is_none());
    queue.pause(false);
    let stale = || Captured {
        width: 1,
        height: 1,
        stride: 3,
        pixels: &[1, 2, 3],
    };
    queue.submit_frame(Some(read), stale()).unwrap();
    assert!(queue.take_running().unwrap().pixels.is_empty());
    let read = queue.capture_generation().unwrap();
    queue.submit(1, 1, 3, &[7, 8, 9]).unwrap();
    queue.submit_frame(Some(read), stale()).unwrap();
    assert_eq!(queue.take_running().unwrap().pixels, [7, 8, 9, 0]);
    assert!(queue.take_running().unwrap().pixels.is_empty());
    queue.shutdown();
    assert!(queue.capture_generation().is_none());
}
