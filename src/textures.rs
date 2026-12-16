//! One decoder serves ordered texture requests. A cancelled request can never
//! deliver its pixels to a later texture, including one with the same filename.
mod artwork;
mod camera;
mod capture;
mod display;
pub(crate) use capture::camera_available;
pub use capture::{Capture, open_camera};
pub(crate) use display::prefetch_skin;
#[cfg(feature = "native-tests")]
pub use display::request;
pub use display::{DisplayLoader, Ticket, display_loader, upload_frame};
mod geometry;
pub(crate) use geometry::append_quad;
pub use geometry::{layout, rectangle, solid, song_icon};
mod mesh;
mod resident;
pub use resident::Texture;
mod upload;
#[cfg(feature = "native-tests")]
use upload::upload_image;
mod worker;
pub use camera::{Camera, camera};
use ffi::{Format, Load, Raster};
pub use mesh::load_obj;
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
#[cfg(feature = "desktop-sdl")]
pub(crate) use upload::set_anisotropy;
pub use upload::{placeholder, text_raster, video_levels};
#[cfg(feature = "native-tests")]
pub use worker::loader;
pub use worker::{Loader, Worker, worker};

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "textures")]
pub mod ffi {
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Anchor {
        Center,
        Start,
        End,
    }
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Sizing {
        Width,
        Height,
        Inside,
        Outside,
        Stretch,
    }
    #[derive(Debug, Copy, Clone)]
    struct Layout {
        aspect: f32,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        horizontal: Anchor,
        vertical: Anchor,
        screen: Anchor,
    }
    #[derive(Debug, Copy, Clone)]
    struct Uv {
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Direction {
        #[cxx_name = "HORIZONTAL"]
        Horizontal,
        #[cxx_name = "VERTICAL"]
        Vertical,
        #[cxx_name = "CIRCULAR"]
        Circular,
    }
    #[derive(Debug, Copy, Clone)]
    struct Gauge {
        direction: Direction,
        begin: f32,
        end: f32,
        sliding: bool,
    }
    struct Fill {
        x: f32,
        y: f32,
        uv: Uv,
    }
    impl Vec<Vertex> {}
    #[derive(Debug, Copy, Clone, Default)]
    struct Vertex {
        position: [f32; 3],
        uv: [f32; 2],
        normal: [f32; 3],
        color: [f32; 4],
    }
    #[repr(i32)]
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Wrap {
        Clamp = 0x812f,
        Repeat = 0x2901,
    }
    #[derive(Default)]
    struct Sampler {
        wrap: i32,
    }
    #[derive(Debug)]
    struct Quad {
        vertices: [Vertex; 4],
        wrap: Wrap,
    }

    #[namespace = "pix"]
    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Format {
        #[cxx_name = "INT_ARGB"]
        Argb,
        #[cxx_name = "CHAR_RGBA"]
        Rgba,
        #[cxx_name = "RGB"]
        Rgb,
        #[cxx_name = "BGR"]
        Bgr,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Blend {
        Empty,
        Alpha,
        Premultiplied,
        Additive,
    }
    #[derive(Debug, Default)]
    struct BlendState {
        source: u32,
        destination: u32,
    }
    #[derive(Debug, Copy, Clone, Default)]
    struct Storage {
        area: Layout,
        width: u32,
        height: u32,
        blend: Blend,
        levels: u8,
    }
    struct Transfer {
        internal_format: i32,
        set_max_level: bool,
        channels: u32,
        element: u32,
        swap: bool,
        reuse: bool,
        configure: bool,
        anisotropy: u8,
        min_filter: i32,
        mag_filter: i32,
    }

    #[derive(Debug, Default)]
    struct Load {
        ticket: u64,
        path: Vec<u8>,
    }
    #[derive(Debug, Default)]
    struct Raster {
        ticket: u64,
        pixels: Vec<u8>,
        width: u32,
        height: u32,
        aspect: f32,
        timestamp: f64,
        format: Format,
    }
    struct Recording {
        file: Vec<u8>,
        codec: [u8; 4],
        fps: f32,
        width: i32,
        height: i32,
    }
    struct Captured<'a> {
        width: u32,
        height: u32,
        stride: usize,
        pixels: &'a [u8],
    }
    // SAFETY: the device and borrowed BGR image stay on one worker.
    // The source holds the contiguous data until its next mutable call.
    unsafe extern "C++" {
        include!("capture.hh");
        type FrameSource;
        fn open_device(id: i32) -> Result<UniquePtr<FrameSource>>;
        fn width(self: &FrameSource) -> Result<f64>;
        fn height(self: &FrameSource) -> Result<f64>;
        fn set_size(self: Pin<&mut FrameSource>, width: i32, height: i32) -> Result<()>;
        fn recording_rate(self: &FrameSource, fps: &mut f64) -> Result<bool>;
        fn start_recording(self: Pin<&mut FrameSource>, recording: &Recording) -> Result<bool>;
        fn read_image(self: Pin<&mut FrameSource>) -> Result<Captured<'_>>;
    }

    #[derive(Debug, PartialEq, Eq)]
    enum JpegStatus {
        Decoded,
        HeaderError,
        DecodeError,
    }
    struct JpegLayout {
        stride: usize,
        expand_gray: bool,
    }

    #[derive(Default)]
    struct SvgBounds {
        width: f64,
        height: f64,
        modern: bool,
        intrinsic: bool,
    }

    // SAFETY: the decoder is synchronous and retains neither the path
    // nor the raster. The worker exclusively owns the raster during I/O.
    // The desktop holds the target alive during submit. Its GL driver
    // consumes the raster synchronously on the display thread.
    unsafe extern "C++" {
        include!("texturedecode.hh");
        type DeviceTexture;
        fn bind_texture(self: &DeviceTexture);
        fn wrap(self: &DeviceTexture, mode: Wrap);
        fn draw_glyph(self: &DeviceTexture, first: i32);
        fn upload(
            self: &DeviceTexture,
            frame: &Raster,
            transfer: &Transfer,
            levels: u8,
        ) -> Result<()>;
        fn ensure_levels(self: &DeviceTexture, levels: u8) -> Result<()>;
        #[cfg(feature = "native-tests")]
        type ImageTarget;
        #[cfg(feature = "native-tests")]
        fn snapshot(self: &ImageTarget) -> Storage;
        #[cfg(feature = "native-tests")]
        fn submit(
            self: &ImageTarget,
            frame: &Raster,
            storage: &Storage,
            transfer: &Transfer,
        ) -> Result<()>;
        type Svg;
        fn open_svg(path: &[u8], bounds: &mut SvgBounds) -> Result<UniquePtr<Svg>>;
        fn view_box(self: &Svg, width: &mut f64, height: &mut f64) -> bool;
        fn rasterize(self: &Svg, bounds: &SvgBounds, factor: f32, frame: &mut Raster)
        -> Result<()>;
        fn decode_jpeg(data: &[u8], frame: &mut Raster) -> Result<JpegStatus>;
        fn decode_other(path: &[u8], frame: &mut Raster) -> Result<bool>;
        fn webp_info(data: &[u8], width: &mut i32, height: &mut i32) -> bool;
        fn webp_rgba(data: &[u8], pixels: &mut [u8], stride: i32) -> bool;
    }

    #[cfg(feature = "native-tests")]
    impl WeakPtr<ImageTarget> {}
    impl UniquePtr<DeviceTexture> {}

    extern "Rust" {
        fn select_wrap(self: &mut Sampler, mode: Wrap, error: u32) -> bool;
        fn blend(self: &mut BlendState, mode: Blend) -> bool;
        fn fill(self: &Gauge, value: f32, width: f32, height: f32) -> Result<Fill>;
        fn layout(aspect: f32) -> Layout;
        fn rectangle(x: f32, y: f32, width: f32, height: f32) -> Layout;
        fn left_at(self: &mut Layout, x: f32) -> &mut Layout;
        fn middle(self: &mut Layout, x: f32) -> &mut Layout;
        fn right_at(self: &mut Layout, x: f32) -> &mut Layout;
        fn top_at(self: &mut Layout, y: f32) -> &mut Layout;
        fn center(self: &mut Layout, y: f32) -> &mut Layout;
        fn bottom_at(self: &mut Layout, y: f32) -> &mut Layout;
        fn screen_top(self: &mut Layout, y: f32) -> &mut Layout;
        fn screen_center(self: &mut Layout, y: f32) -> &mut Layout;
        fn screen_bottom(self: &mut Layout, y: f32) -> &mut Layout;
        fn centered(self: &mut Layout, x: f32, y: f32) -> &mut Layout;
        fn shift(self: &mut Layout, x: f32, y: f32) -> &mut Layout;
        fn fixed_width(self: &mut Layout, width: f32) -> &mut Layout;
        fn fixed_height(self: &mut Layout, height: f32) -> &mut Layout;
        fn stretch(self: &mut Layout, width: f32, height: f32) -> &mut Layout;
        fn fit_inside(self: &mut Layout, width: f32, height: f32) -> &mut Layout;
        fn right_edge(self: &Layout) -> f32;
        fn center_x(self: &Layout) -> f32;
        fn bottom_edge(self: &Layout, virtual_height: f32) -> f32;
        fn center_y(self: &Layout, virtual_height: f32) -> f32;
        fn left(self: &Layout) -> f32;
        fn top(self: &Layout, virtual_height: f32) -> f32;
        fn solid(left: f32, top: f32, right: f32, bottom: f32) -> Quad;

        type Camera;
        type Capture;
        fn open_camera(id: i32, enabled: bool) -> Result<Box<Capture>>;
        fn frames(self: &Capture) -> &Camera;
        fn pause(self: &Camera, paused: bool);
        fn running(self: &Camera) -> bool;
        fn take(self: &Camera) -> Raster;
        fn recycle(self: &Camera, pixels: Vec<u8>);

        #[cfg(feature = "native-tests")]
        type Loader;
        #[derive(ExternType)]
        type DisplayLoader;
        #[cfg(feature = "native-tests")]
        type Ticket;
        fn display_loader() -> Result<Box<DisplayLoader>>;
        #[cfg(feature = "native-tests")]
        fn request(path: &[u8], image: &SharedPtr<ImageTarget>) -> Result<Box<Ticket>>;
        fn upload_frame() -> Result<()>;
        #[cfg(feature = "native-tests")]
        fn loader() -> Result<Box<Loader>>;
        #[cfg(feature = "native-tests")]
        fn push(self: &Loader, path: &[u8], image: &SharedPtr<ImageTarget>) -> Result<u64>;
        #[cfg(feature = "native-tests")]
        fn remove(self: &Loader, ticket: u64);
        #[cfg(feature = "native-tests")]
        fn apply(self: &Loader) -> Result<()>;
        fn resize(self: &mut Raster, width: u32, height: u32) -> Result<()>;
        fn jpeg_layout(
            self: &mut Raster,
            width: u32,
            height: u32,
            components: i32,
        ) -> Result<JpegLayout>;
    }
}

impl Default for Format {
    fn default() -> Self {
        Self::Rgba
    }
}

// Only one decoder thread can have a ticket in flight.
#[derive(Default)]
struct State {
    last: u64,
    pending: BTreeMap<u64, Vec<u8>>,
    decoding: Option<u64>,
    ready: BTreeMap<u64, Raster>,
    stopped: bool,
    reserved: BTreeMap<u64, Reserved>,
}

struct Reserved {
    path: Vec<u8>,
    frame: Option<Raster>,
}

/// A graph can request the alternate fretboard before it owns an OpenGL
/// texture for it. Dropping the reservation after a claim must leave the
/// real texture's ticket intact.
pub struct Prefetch {
    jobs: Arc<Jobs>,
    ticket: u64,
}

impl Drop for Prefetch {
    fn drop(&mut self) {
        let mut state = self.jobs.lock();
        let Some(reserved) = state.reserved.remove(&self.ticket) else {
            return; // A screen has claimed the request.
        };
        let ready = state.cancel(self.ticket);
        drop(state);
        drop((reserved, ready));
    }
}

impl State {
    fn next_request(&mut self) -> Option<(u64, Vec<u8>)> {
        // Preserve ticket order within each priority. Speculative work
        // must not delay queued images already needed for drawing.
        if !self.reserved.is_empty()
            && let Some(&ticket) = self.pending.keys().find(|t| !self.reserved.contains_key(t))
        {
            return self.pending.remove_entry(&ticket);
        }
        self.pending.pop_first()
    }

    fn cancel(&mut self, ticket: u64) -> Option<Raster> {
        if self.decoding == Some(ticket) {
            self.decoding = None;
        }
        self.pending.remove(&ticket);
        self.ready.remove(&ticket)
    }
}

#[derive(Default)]
pub struct Jobs {
    state: Mutex<State>,
    wake: Condvar,
}

pub fn new_jobs() -> Box<Jobs> {
    Box::default()
}

impl Jobs {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn prefetch(self: &Arc<Self>, path: &[u8]) -> Result<Box<Prefetch>, &'static str> {
        if path.is_empty() {
            return Err("Missing texture path");
        }
        let ticket = self.request(path, true)?;
        Ok(Box::new(Prefetch {
            jobs: Arc::clone(self),
            ticket,
        }))
    }

    pub fn enqueue(&self, path: &[u8]) -> Result<u64, &'static str> {
        self.request(path, false)
    }

    fn request(&self, path: &[u8], reserve: bool) -> Result<u64, &'static str> {
        let mut state = self.lock();
        if state.stopped {
            return Err("Texture loader has stopped");
        }
        if !reserve
            && let Some(ticket) = state
                .reserved
                .iter()
                .find_map(|(&ticket, r)| (r.path == path).then_some(ticket))
        {
            if let Some(frame) = state.reserved.remove(&ticket).and_then(|r| r.frame) {
                state.ready.insert(ticket, frame);
            }
            return Ok(ticket);
        }
        let ticket = state
            .last
            .checked_add(1)
            .ok_or("Texture tickets exhausted")?;
        state.last = ticket;
        if path.is_empty() {
            // The host treats an empty path as an already completed bitmap.
            state.ready.insert(
                ticket,
                Raster {
                    ticket,
                    ..Raster::default()
                },
            );
        } else {
            if reserve {
                state.reserved.insert(
                    ticket,
                    Reserved {
                        path: path.to_vec(),
                        frame: None,
                    },
                );
            }
            state.pending.insert(ticket, path.to_vec());
            self.wake.notify_one();
        }
        Ok(ticket)
    }

    pub fn cancel(&self, ticket: u64) {
        let mut state = self.lock();
        // Free decoded pixels after the queue is available again.
        let reserved = state.reserved.remove(&ticket);
        let ready = state.cancel(ticket);
        drop(state);
        drop((reserved, ready));
    }

    /// The zero ticket wakes the decoder at shutdown without loading any
    /// further files. No lock is held during I/O or texture uploads.
    pub fn wait(&self) -> Load {
        let mut state = self
            .wake
            .wait_while(self.lock(), |state| {
                !state.stopped && state.pending.is_empty()
            })
            .unwrap_or_else(|e| e.into_inner());
        if !state.stopped
            && let Some((ticket, path)) = state.next_request()
        {
            state.decoding = Some(ticket);
            return Load { ticket, path };
        }
        Load::default()
    }

    pub fn finish(&self, raster: Raster) {
        let mut state = self.lock();
        if state.decoding == Some(raster.ticket) {
            state.decoding = None;
            if let Some(slot) = state.reserved.get_mut(&raster.ticket) {
                slot.frame = Some(raster);
            } else {
                state.ready.insert(raster.ticket, raster);
            }
        }
    }

    /// One display update applies exactly the set completed at frame start.
    pub fn take_ready(&self) -> Vec<Raster> {
        let ready = std::mem::take(&mut self.lock().ready);
        ready.into_values().collect()
    }

    pub fn stop(&self) {
        let mut state = self.lock();
        let last = state.last;
        let abandoned = std::mem::replace(
            &mut *state,
            State {
                last,
                stopped: true,
                ..State::default()
            },
        );
        drop(state);
        self.wake.notify_all();
        drop(abandoned);
    }
}

/// Grow with zero fill, preserving earlier pixels when reusing an allocation.
pub fn resize_pixels(pixels: &mut Vec<u8>, size: usize) -> Result<(), &'static str> {
    pixels
        .try_reserve_exact(size.saturating_sub(pixels.len()))
        .map_err(|_| "Cannot allocate pixel buffer")?;
    pixels.resize(size, 0);
    Ok(())
}

#[cfg(test)]
mod prefetch_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn prefetch_waits_for_a_real_texture_and_avoids_a_second_decode() {
        for complete in [true, false] {
            let jobs = Arc::new(Jobs::default());
            let held = jobs.prefetch(b"bassneck.svg").unwrap();
            let ticket = jobs.wait().ticket;
            let finish = || {
                jobs.finish(Raster {
                    ticket,
                    pixels: vec![11, 22, 33],
                    ..Default::default()
                })
            };
            if complete {
                finish();
                assert!(jobs.take_ready().is_empty());
            }
            assert_eq!(jobs.enqueue(b"bassneck.svg"), Ok(ticket));
            drop(held);
            if !complete {
                finish();
            }
            let ready = jobs.take_ready();
            assert_eq!(ready.len(), 1);
            assert_eq!(ready[0].pixels, [11, 22, 33]);
            assert!(jobs.lock().pending.is_empty());
            assert!(jobs.take_ready().is_empty());
        }
    }

    #[test]
    fn a_visible_texture_goes_before_unclaimed_artwork() {
        let jobs = Arc::new(Jobs::default());
        let _held = jobs.prefetch(b"bassneck.svg").unwrap();
        let visible = jobs.enqueue(b"score.svg").unwrap();
        assert_eq!(jobs.wait().ticket, visible);
        jobs.cancel(visible);
        assert_eq!(jobs.wait().path, b"bassneck.svg");
    }

    #[test]
    fn abandoned_preloads_release_pending_and_inflight_work() {
        let jobs = Arc::new(Jobs::default());
        drop(jobs.prefetch(b"drumneck.svg").unwrap());
        assert!(jobs.lock().pending.is_empty());
        let next = jobs.prefetch(b"guitarneck.svg").unwrap();
        let ticket = jobs.wait().ticket;
        drop(next);
        jobs.finish(Raster {
            ticket,
            ..Default::default()
        });
        assert!(jobs.take_ready().is_empty());
        let fresh = jobs.enqueue(b"guitarneck.svg").unwrap();
        assert_ne!(fresh, ticket);
        assert_eq!(jobs.wait().ticket, fresh);
    }
}
