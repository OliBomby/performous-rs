//! Open, use and close the capture device on the same thread. Initialization
//! is synchronous for the caller so the screen can handle device failures.
use super::{Camera, ffi};
use crate::logging::{
    self,
    ffi::{Level, System},
};
use crate::playback::{CameraFeed, DecoderStop};
use std::{
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

/// Both the playlist and singing screen can continue without video input.
pub(crate) fn camera_available(result: Result<bool, impl std::fmt::Display>) -> bool {
    result.unwrap_or_else(|error| {
        logging::record(
            System::WEBCAM,
            Level::Error,
            format!("Exception={error}").as_bytes(),
        );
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
            let mut source = match connect(id, &cancel) {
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
                    let capture = source.next().map_err(|e| e.to_string()).and_then(|image| {
                        queue
                            .submit_frame(Some(generation), image)
                            .map_err(String::from)
                    });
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
    logging::record_message(System::WEBCAM, Level::Warning, message);
}

type ResultOf<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Writer {
    #[cfg(performous_desktop)]
    recorder: Option<crate::av::Recorder>,
    pts: i64,
}

impl Writer {
    fn open(&mut self, options: &ffi::Recording) -> bool {
        self.pts = 0;
        #[cfg(performous_desktop)]
        {
            self.recorder = crate::av::Recorder::open(options);
            self.recorder.is_some()
        }
        #[cfg(not(performous_desktop))]
        {
            let _ = options;
            false
        }
    }

    fn write(&mut self, frame: &ffi::Captured) -> ResultOf<()> {
        #[cfg(performous_desktop)]
        if let Some(recorder) = &mut self.recorder {
            recorder.write_image(frame, self.pts)?;
            self.pts += 1;
        }
        #[cfg(not(performous_desktop))]
        let _ = frame;
        Ok(())
    }
}

enum Device<'a> {
    Live(CameraFeed<'a>, Writer),
    #[cfg(feature = "native-tests")]
    Script(cxx::UniquePtr<ffi::FrameSource>, bool),
}

impl<'a> Device<'a> {
    fn open(id: i32, stop: &'a DecoderStop) -> ResultOf<Option<Self>> {
        #[cfg(feature = "native-tests")]
        if ffi::scripted_camera() {
            let device = ffi::open_device(id)?;
            return Ok((!device.is_null()).then_some(Self::Script(device, false)));
        }
        Ok(CameraFeed::open(stop, id)
            .ok()
            .map(|feed| Self::Live(feed, Writer::default())))
    }

    fn configure(&mut self) -> ResultOf<()> {
        let (width, height, rate) = match self {
            Self::Live(feed, _) => {
                let mode = &feed.mode;
                (
                    f64::from(mode.width),
                    f64::from(mode.height),
                    mode.record.then_some(mode.fps),
                )
            }
            #[cfg(feature = "native-tests")]
            Self::Script(device, _) => {
                if device.width()? < 640. || device.height()? < 480. {
                    device.pin_mut().set_size(640, 480)?;
                }
                let mut fps = 0.;
                (
                    device.width()?,
                    device.height()?,
                    device.recording_rate(&mut fps)?.then_some(fps),
                )
            }
        };
        logging::record_message(
            System::WEBCAM,
            Level::Info,
            format!("Frame dimensions={width}x{height}"),
        );
        let Some(fps) = rate else { return Ok(()) };
        let options = recording(&crate::assets::locations().home.bytes, fps, width, height)?;
        let opened = match self {
            Self::Live(_, writer) => writer.open(&options),
            #[cfg(feature = "native-tests")]
            Self::Script(device, record) => {
                *record = device.pin_mut().start_recording(&options)?;
                *record
            }
        };
        if !opened {
            warn("Could not initialize saving of webcam video.");
        }
        Ok(())
    }

    // A failed recording skips just this picture and leaves capture active.
    fn next(&mut self) -> ResultOf<ffi::Captured<'_>> {
        match self {
            Self::Live(feed, writer) => {
                let frame = feed.next()?;
                writer.write(&frame)?;
                Ok(frame)
            }
            #[cfg(feature = "native-tests")]
            Self::Script(source, record) => {
                source.pin_mut().capture_image()?;
                if *record {
                    source.pin_mut().record_image()?;
                }
                Ok(source.pin_mut().image_pixels()?)
            }
        }
    }
}

fn connect(id: i32, stop: &DecoderStop) -> Result<Device<'_>, String> {
    let open = |id| Device::open(id, stop).map_err(|e| e.to_string());
    let mut device = open(id)?;
    if device.is_none() && id != 0 {
        warn(format!(
            "Failed opening webcam id={id}. Trying autoddection..."
        ));
        device = open(0)?;
    }
    let mut device = device.ok_or("Could not initialize webcam capturing!")?;
    device.configure().map_err(|e| e.to_string())?;
    Ok(device)
}

#[cfg(feature = "native-tests")]
pub(super) fn camera_sample(path: &[u8], ntsc: bool) -> ResultOf<ffi::Raster> {
    let stop = DecoderStop::default();
    let mut feed = CameraFeed::start(
        &stop,
        "lavfi",
        if ntsc {
            "color=c=red:size=64x48:rate=30000/1001,format=bgr24"
        } else {
            "color=c=red:size=64x48:rate=25,format=bgr24"
        },
        "",
    )?;
    let mut options = recording(
        b".",
        feed.mode.fps,
        f64::from(feed.mode.width),
        f64::from(feed.mode.height),
    )?;
    options.file = path.to_vec();
    let mut writer = Writer::default();
    if !writer.open(&options) {
        return Err("Missing test recorder".into());
    }
    let camera = Camera::default();
    camera.pause(false);
    for _ in 0..12 {
        let frame = feed.next()?;
        writer.write(&frame)?;
        camera.submit_frame(None, frame)?;
    }
    Ok(camera.take())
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

fn recording(home: &[u8], rate: f64, width: f64, height: f64) -> std::io::Result<ffi::Recording> {
    let path = crate::library::native_path(home)?.join("performous-webcam_out.mpg");
    // The original writer narrowed the driver rate before testing it.
    let fps = rate as f32;
    let fps = if fps > 0. { fps } else { 30. };
    Ok(ffi::Recording {
        file: path.into_os_string().into_encoded_bytes(),
        codec: *b"PIM1",
        fps,
        rate: mpeg_rate(fps),
        width: width as i32,
        height: height as i32,
    })
}

#[test]
fn webcam_recording_preserves_the_home_path_and_narrows_before_the_fallback() {
    let home = "Música".as_bytes();
    for rate in [f64::NAN, -1., 0., f64::MIN_POSITIVE] {
        let options = recording(home, rate, 640.5, 479.9).unwrap();
        assert_eq!(options.fps, 30.);
        assert_eq!(options.codec, *b"PIM1");
        assert_eq!((options.width, options.height), (640, 479));
        let path = crate::library::native_path(&options.file).unwrap();
        assert_eq!(path.parent(), Some(std::path::Path::new("Música")));
        assert_eq!(path.file_name().unwrap(), "performous-webcam_out.mpg");
    }
}
