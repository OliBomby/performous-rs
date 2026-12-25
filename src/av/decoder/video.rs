use super::*;

pub(crate) struct VideoScaler {
    scaler: Owner<Scaler>,
    width: i32,
    height: i32,
    format: i32,
}

impl VideoScaler {
    pub(crate) fn matches(&self, frame: &DecodedFrame) -> bool {
        self.width == frame.width && self.height == frame.height && self.format == frame.pixel_format
    }
}

// SAFETY: camera mode is queried after the decoder has opened its
// selected stream. All plane accesses use the current decoded frame.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn sws_isSupportedInput(format: i32) -> i32;
    safe fn performous_av_has_pixels(frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_codec_width(codec: Handle<'_, CodecContext>) -> i32;
    safe fn performous_av_codec_height(codec: Handle<'_, CodecContext>) -> i32;
    safe fn av_guess_frame_rate(input: Handle<'_, Input>, stream: Handle<'_, Stream>, frame: Null) -> Rational;
    safe fn performous_av_record_camera() -> i32;
}

impl Decoder<'_> {
    pub(crate) fn camera_mode(&self, mode: &mut CameraMode) -> Result<()> {
        let ctx = self.context()?;
        mode.width = performous_av_codec_width(ctx);
        mode.height = performous_av_codec_height(ctx);
        let rate = av_guess_frame_rate(self.input()?, self.stream()?, NONE);
        mode.fps = if rate.den == 0 {
            0.
        } else {
            f64::from(rate.num) / f64::from(rate.den)
        };
        mode.record = performous_av_record_camera() != 0;
        Ok(())
    }

    pub(crate) fn receive_video(&mut self) -> Result<DecodedFrame> {
        self.receive(false)
    }

    fn picture(&self) -> Result<Handle<'_, Frame>> {
        self.frame
            .as_ref()
            .map(Owner::handle)
            .ok_or_else(|| Error::other("Invalid RGB frame buffer"))
    }
    pub(crate) fn video_scaler(&self) -> Result<VideoScaler> {
        let frame = self.picture()?;
        let width = performous_av_width(frame);
        let height = performous_av_height(frame);
        let format = performous_av_format(frame);
        if width <= 0 || height <= 0 {
            return Err(Error::other("Invalid RGB frame buffer"));
        }
        if performous_av_has_pixels(frame) == 0 || sws_isSupportedInput(format) == 0 {
            return Err(Error::other("Invalid video pixel format"));
        }
        const RGB24: i32 = 2;
        const BGR24: i32 = 3;
        const POINT: i32 = 0x10;
        let output = if self.driver.is_some() { BGR24 } else { RGB24 };
        let scaler = sws_getContext(width, height, format, width, height, output, POINT, NONE, NONE, NONE)
            .ok_or_else(|| Error::other("Cannot initialize video conversion"))?;
        Ok(VideoScaler {
            scaler,
            width,
            height,
            format,
        })
    }
    pub(crate) fn convert_video(
        &mut self,
        conversion: &mut VideoScaler,
        pixels: &mut [u8],
        stride: u32,
    ) -> Result<i32> {
        let frame = self.picture()?;
        if conversion.width != performous_av_width(frame)
            || conversion.height != performous_av_height(frame)
            || stride > i32::MAX as u32
            || stride / 3 < conversion.width as u32
            || (pixels.len() as u64) < u64::from(stride) * conversion.height as u64 + 64
        {
            return Err(Error::other("Invalid RGB frame buffer"));
        }
        if performous_av_has_pixels(frame) == 0 || conversion.format != performous_av_format(frame) {
            return Err(Error::other("Invalid video pixel format"));
        }
        // Keep all four plane entries available, including null unused
        // planes, and reserve FFmpeg's extra row-end padding above.
        let planes = std::array::from_fn(|i| {
            Pixels(
                if i == 0 {
                    pixels.as_mut_ptr()
                } else {
                    std::ptr::null_mut()
                },
                PhantomData,
            )
        });
        Ok(sws_scale(
            conversion.scaler.handle(),
            performous_av_planes(frame),
            performous_av_strides(frame),
            0,
            conversion.height,
            (&planes).into(),
            (&[stride as i32, 0, 0, 0]).into(),
        ))
    }
}
