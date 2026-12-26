//! Open, use and close the capture device on the same thread. Initialization
//! is synchronous for the caller so the screen can handle device failures.
use super::{Camera, types};
use crate::logging::{self, Level, System};
use crate::playback::{CameraFeed, DecoderStop};
use std::{
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

/// Both the playlist and singing screen can continue without video input.
pub(crate) fn camera_available(result: Result<bool, impl std::fmt::Display>) -> bool {
    result.unwrap_or_else(|error| {
        logging::record(System::Webcam, Level::Error, format!("Exception={error}").as_bytes());
        false
    })
}

pub struct Capture {
    frames: Arc<Camera>,
    worker: Option<JoinHandle<()>>,
    stop: Arc<DecoderStop>,
}

impl Capture {
    pub fn frames(&self) -> &Camera {
        &self.frames
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.request();
        self.frames.shutdown();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn open_camera(id: i32, enabled: bool) -> Result<Box<Capture>, String> {
    open_camera_with(id, enabled, |id, stop| Device::open(id, stop))
}

type OpenDevice = fn(i32, &DecoderStop) -> Option<Device<'_>>;

fn open_camera_with(id: i32, enabled: bool, open: OpenDevice) -> Result<Box<Capture>, String> {
    let frames = Arc::new(Camera::default());
    let stop = Arc::new(DecoderStop::default());
    if !enabled {
        frames.shutdown();
        return Ok(Box::new(Capture {
            frames,
            worker: None,
            stop,
        }));
    }
    let queue = Arc::clone(&frames);
    let cancel = Arc::clone(&stop);
    let (sender, ready) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("webcam".into())
        .spawn(move || {
            let mut source = match connect(id, &cancel, open) {
                Ok(source) => source,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
            queue.pause(false);
            if sender.send(Ok(())).is_err() {
                return;
            }
            loop {
                if let Some(generation) = queue.capture_generation() {
                    let capture = source
                        .next()
                        .map_err(|e| e.to_string())
                        .and_then(|image| queue.submit_frame(Some(generation), image).map_err(String::from));
                    if let Err(error) = capture {
                        warn(format!("Error capturing frame. Exception={error}"));
                    }
                }
                if !queue.sleep() {
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let capture = Box::new(Capture {
        frames,
        worker: Some(worker),
        stop,
    });
    ready.recv().map_err(|e| e.to_string())??;
    Ok(capture)
}

fn warn(message: impl Into<Vec<u8>>) {
    logging::record_message(System::Webcam, Level::Warning, message);
}

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Writer {
    recorder: Option<crate::av::Recorder>,
    pts: i64,
}

impl Writer {
    fn open(&mut self, options: &types::Recording) -> bool {
        self.pts = 0;

        {
            self.recorder = crate::av::Recorder::open(options);
            self.recorder.is_some()
        }
    }

    fn write(&mut self, frame: &types::Captured) -> ResultOf<()> {
        if let Some(recorder) = &mut self.recorder {
            recorder.write_image(frame, self.pts)?;
            self.pts += 1;
        }

        Ok(())
    }
}

struct Device<'a> {
    feed: CameraFeed<'a>,
    writer: Writer,
}

impl<'a> Device<'a> {
    fn open(id: i32, stop: &'a DecoderStop) -> Option<Self> {
        CameraFeed::open(stop, id).ok().map(|feed| Self {
            feed,
            writer: Writer::default(),
        })
    }

    fn configure(&mut self) -> ResultOf<()> {
        let mode = &self.feed.mode;
        let width = f64::from(mode.width);
        let height = f64::from(mode.height);
        let rate = mode.record.then_some(mode.fps);
        logging::record_message(
            System::Webcam,
            Level::Info,
            format!("Frame dimensions={width}x{height}"),
        );
        let Some(fps) = rate else { return Ok(()) };
        let options = recording(&crate::assets::locations().home, fps, width, height);
        if !self.writer.open(&options) {
            warn("Could not initialize saving of webcam video.");
        }
        Ok(())
    }

    // A failed recording skips just this picture and leaves capture active.
    fn next(&mut self) -> ResultOf<types::Captured<'_>> {
        let frame = self.feed.next()?;
        self.writer.write(&frame)?;
        Ok(frame)
    }
}

fn connect(id: i32, stop: &DecoderStop, open: OpenDevice) -> Result<Device<'_>, String> {
    let mut device = open(id, stop);
    if device.is_none() && id != 0 {
        warn(format!("Failed opening webcam id={id}. Trying autoddection..."));
        device = open(0, stop);
    }
    let mut device = device.ok_or("Could not initialize webcam capturing!")?;
    device.configure().map_err(|e| e.to_string())?;
    Ok(device)
}

#[test]
fn camera_worker_joins_failed_startup_without_accessing_real_devices() {
    for id in [0, 3] {
        let Err(message) = open_camera_with(id, true, |_, _| None) else {
            panic!("No capture device was supplied");
        };
        assert_eq!(message, "Could not initialize webcam capturing!");
    }
}

// MPEG-1 stores a frame-rate code. Recover the exact NTSC rational
// after the original camera API's float conversion.
fn mpeg_rate(fps: f32) -> [i32; 2] {
    const RATES: [[i32; 2]; 12] = [
        [24000, 1001],
        [24, 1],
        [25, 1],
        [30000, 1001],
        [30, 1],
        [50, 1],
        [60000, 1001],
        [60, 1],
        [15, 1],
        [5, 1],
        [10, 1],
        [12, 1],
    ];
    let distance = |[n, d]: [i32; 2]| (f64::from(n) / f64::from(d) - f64::from(fps)).abs();
    RATES
        .into_iter()
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
        .unwrap()
}

fn recording(home: &std::path::Path, rate: f64, width: f64, height: f64) -> types::Recording {
    let path = home.join("performous-webcam_out.mpg");
    // The original writer narrowed the driver rate before testing it.
    let fps = rate as f32;
    let fps = if fps > 0. { fps } else { 30. };
    types::Recording {
        file: path.into_os_string().into_encoded_bytes(),
        codec: *b"PIM1",
        fps,
        rate: mpeg_rate(fps),
        width: width as i32,
        height: height as i32,
    }
}

#[test]
fn webcam_recording_preserves_the_home_path_and_narrows_before_the_fallback() {
    let home = std::path::Path::new("Música");
    for rate in [f64::NAN, -1., 0., f64::MIN_POSITIVE] {
        let options = recording(home, rate, 640.5, 479.9);
        assert_eq!(options.fps, 30.);
        assert_eq!(options.codec, *b"PIM1");
        assert_eq!((options.width, options.height), (640, 479));
        let path = crate::library::native_path(&options.file).unwrap();
        assert_eq!(path.parent(), Some(std::path::Path::new("Música")));
        assert_eq!(path.file_name().unwrap(), "performous-webcam_out.mpg");
    }
}
