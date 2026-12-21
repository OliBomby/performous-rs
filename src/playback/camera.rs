//! A camera has no song clock, transport seeks or presentation queue.
//! Keep the driver, decoder and scaler on the capture thread.
use super::{DecoderStop, startup, types};
use crate::av::{Decoder as Codec, VideoScaler};
use crate::textures::{resize_pixels, types::Captured};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(crate) struct CameraFeed<'a> {
    codec: Codec<'a>,
    stop: &'a DecoderStop,
    track: types::Track,
    pub mode: types::CameraMode,
    format: Option<(i32, i32, i32)>,
    scaler: Option<VideoScaler>,
    pixels: Vec<u8>,
}

impl<'a> CameraFeed<'a> {
    pub fn open(stop: &'a DecoderStop, id: i32) -> Result<Self> {
        let (driver, path) = if cfg!(target_os = "windows") {
            #[cfg(all(windows, performous_avdevice))]
            let name = crate::av::camera::name(id).unwrap_or_default();
            #[cfg(not(all(windows, performous_avdevice)))]
            let name = String::new();
            if name.is_empty() {
                return Err("No such camera".into());
            }
            ("dshow", format!("video={name}"))
        } else if cfg!(target_os = "macos") {
            ("avfoundation", format!("{id}:none"))
        } else {
            ("video4linux2", format!("/dev/video{id}"))
        };
        let feed = Self::start(stop, driver, &path, "")?;
        if feed.mode.width >= 640 && feed.mode.height >= 480 {
            return Ok(feed);
        }
        // Many drivers require exclusive access. Release the original mode
        // before negotiating VGA, then restore it if VGA isn't supported.
        drop(feed);
        Self::start(stop, driver, &path, "640x480")
            .or_else(|_| Self::start(stop, driver, &path, ""))
    }

    pub(crate) fn start(
        stop: &'a DecoderStop,
        driver: &str,
        path: &str,
        size: &str,
    ) -> Result<Self> {
        startup::initialize();
        #[cfg(performous_avdevice)]
        crate::av::camera::register();
        let mut codec = Codec::camera(stop, driver, path, size)?;
        let (track, _) = codec.open_video(stop)?;
        let mut mode = types::CameraMode::default();
        codec.camera_mode(&mut mode)?;
        Ok(Self {
            codec,
            stop,
            track,
            mode,
            format: None,
            scaler: None,
            pixels: Vec::new(),
        })
    }

    pub fn next(&mut self) -> Result<Captured<'_>> {
        let codec = &mut self.codec;
        let frame = loop {
            if self.stop.stopped() {
                return Err("Camera stopped".into());
            }
            let frame = codec.receive_video()?;
            if frame.result >= 0 {
                break frame;
            }
            if frame.result != self.track.again {
                return Err(codec
                    .codec_failure(frame.result, "avcodec_receive_frame")
                    .into());
            }
            let packet = codec.read_packet()?;
            if packet.stream < 0 {
                return Err(codec.codec_failure(packet.stream, "av_read_frame").into());
            }
            if packet.stream == self.track.index {
                let sent = codec.send_packet(false)?;
                if sent < 0 {
                    return Err(codec.codec_failure(sent, "avcodec_send_packet").into());
                }
            }
        };
        let format = (frame.width, frame.height, frame.pixel_format);
        if self.format != Some(format) {
            self.scaler = Some(codec.video_scaler()?);
            self.format = Some(format);
        }
        if !(1..=16384).contains(&frame.width) || !(1..=16384).contains(&frame.height) {
            return Err("Invalid webcam frame dimensions".into());
        }
        let width = u32::try_from(frame.width)?;
        let height = u32::try_from(frame.height)?;
        let stride = width.checked_mul(3).ok_or("Invalid BGR webcam frame")?;
        let size = (stride as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_add(64))
            .ok_or("Invalid BGR webcam frame")?;
        resize_pixels(&mut self.pixels, size)?;
        let scaler = self.scaler.as_mut().ok_or("Missing camera scaler")?;
        let rows = codec.convert_video(scaler, &mut self.pixels, stride)?;
        if rows != frame.height {
            return Err("Invalid BGR webcam frame".into());
        }
        Ok(Captured {
            width,
            height,
            stride: stride as usize,
            pixels: &self.pixels[..size - 64],
        })
    }
}
