//! Open, use and close the capture device on the same thread. Initialization
//! is synchronous for the caller so the screen can handle device failures.
use super::{Camera, ffi};
use crate::logging::{
    self,
    ffi::{Level, System},
};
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
}

impl Capture {
    pub fn frames(&self) -> &Camera {
        &self.frames
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.frames.shutdown();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn open_camera(id: i32, enabled: bool) -> Result<Box<Capture>, String> {
    let frames = Arc::new(Camera::default());
    if !enabled {
        frames.shutdown();
        return Ok(Box::new(Capture {
            frames,
            worker: None,
        }));
    }
    let queue = Arc::clone(&frames);
    let (sender, ready) = mpsc::sync_channel(1);
    let worker = thread::Builder::new()
        .name("webcam".into())
        .spawn(move || {
            let (mut source, record) = match connect(id) {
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
                    let capture = next_frame(source.pin_mut(), record)
                        .map_err(|e| e.to_string())
                        .and_then(|image| {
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
    });
    ready.recv().map_err(|e| e.to_string())??;
    Ok(capture)
}

// Write only successfully captured frames. As in Webcam::operator(), a
// writer error skips publication of this frame and the worker retries.
fn next_frame(
    mut source: std::pin::Pin<&mut ffi::FrameSource>,
    record: bool,
) -> Result<ffi::Captured<'_>, cxx::Exception> {
    source.as_mut().capture_image()?;
    if record {
        source.as_mut().record_image()?;
    }
    source.image_pixels()
}

fn warn(message: impl Into<Vec<u8>>) {
    logging::record_message(System::WEBCAM, Level::Warning, message);
}

fn connect(id: i32) -> Result<(cxx::UniquePtr<ffi::FrameSource>, bool), String> {
    let open = |id| ffi::open_device(id).map_err(|e| e.to_string());
    let mut device = open(id)?;
    if device.is_null() && id != 0 {
        warn(format!(
            "Failed opening webcam id={id}. Trying autoddection..."
        ));
        device = open(0)?;
    }
    if device.is_null() {
        return Err("Could not initialize webcam capturing!".into());
    }
    let record = configure(&mut device).map_err(|e| e.to_string())?;
    Ok((device, record))
}

// The original camera keeps its writer only if opening it succeeded.
// A failed writer must leave live capture running.
fn configure(
    device: &mut cxx::UniquePtr<ffi::FrameSource>,
) -> Result<bool, Box<dyn std::error::Error>> {
    if device.width()? < 640. || device.height()? < 480. {
        device.pin_mut().set_size(640, 480)?;
    }
    let size = format!("Frame dimensions={}x{}", device.width()?, device.height()?);
    logging::record_message(System::WEBCAM, Level::Info, size);
    let mut fps = 0.;
    if !device.recording_rate(&mut fps)? {
        return Ok(false);
    }
    // Query the actual dimensions again after the driver negotiated the mode.
    let recording = recording(
        &crate::assets::locations().home.bytes,
        fps,
        device.width()?,
        device.height()?,
    )?;
    let opened = device.pin_mut().start_recording(&recording)?;
    if !opened {
        warn("Could not initialize saving of webcam video.");
    }
    Ok(opened)
}

fn recording(home: &[u8], rate: f64, width: f64, height: f64) -> std::io::Result<ffi::Recording> {
    let path = crate::library::native_path(home)?.join("performous-webcam_out.mpg");
    // OpenCV reports a double. The original writer narrowed before testing it.
    let fps = rate as f32;
    Ok(ffi::Recording {
        file: path.into_os_string().into_encoded_bytes(),
        codec: *b"PIM1",
        fps: if fps > 0. { fps } else { 30. },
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
