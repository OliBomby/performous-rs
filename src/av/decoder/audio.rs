use super::*;

enum Swr {}
impl Resource for Swr {
    fn release(ptr: NonNull<Self>) {
        swr_close(ptr);
        swr_free(&mut Some(ptr));
    }
}

pub(crate) struct Resampler {
    output: Owner<Frame>,
    context: Owner<Swr>,
}

#[repr(transparent)]
struct Samples<'a>(*mut i16, PhantomData<&'a mut [i16]>);
impl<'a> From<&'a mut [i16]> for Samples<'a> {
    fn from(v: &'a mut [i16]) -> Self {
        Self(v.as_mut_ptr(), PhantomData)
    }
}

// SAFETY: each converter owns its descriptor and resampler. FFmpeg
// copies channel layouts when setting options. Plane checks are bounded
// by the current channel count and precede the conversion. The output
// buffer is lent for one synchronous swr_convert_frame call, then cleared.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn swr_alloc() -> Option<Owner<Swr>>;
    safe fn swr_close(ptr: NonNull<Swr>);
    safe fn swr_free(ptr: &mut Option<NonNull<Swr>>);
    safe fn performous_av_audio_rate(ctx: Handle<'_, CodecContext>) -> i32;
    safe fn performous_av_audio_format(ctx: Handle<'_, CodecContext>) -> i32;
    safe fn performous_av_set_audio(frame: Handle<'_, Frame>, format: i32, rate: i32);
    safe fn performous_av_rate(frame: Handle<'_, Frame>) -> i32;
    safe fn av_opt_set_int(swr: Handle<'_, Swr>, name: CStrPtr<'_>, value: i64, flags: i32) -> i32;
    safe fn av_opt_set_sample_fmt(
        swr: Handle<'_, Swr>,
        name: CStrPtr<'_>,
        value: i32,
        flags: i32,
    ) -> i32;
    safe fn swr_init(swr: Handle<'_, Swr>) -> i32;
    safe fn swr_config_frame(
        swr: Handle<'_, Swr>,
        output: Handle<'_, Frame>,
        input: Handle<'_, Frame>,
    ) -> i32;
    safe fn swr_convert_frame(
        swr: Handle<'_, Swr>,
        output: Handle<'_, Frame>,
        input: Handle<'_, Frame>,
    ) -> i32;
    safe fn swr_get_out_samples(swr: Handle<'_, Swr>, count: i32) -> i32;
    safe fn av_get_bytes_per_sample(format: i32) -> i32;
    safe fn av_sample_fmt_is_planar(format: i32) -> i32;
    safe fn performous_av_has_data(frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_has_plane(frame: Handle<'_, Frame>, index: i32) -> i32;
    safe fn performous_av_sample_buffer(
        frame: Handle<'_, Frame>,
        data: Samples<'_>,
        bytes: i32,
        count: i32,
    );
}

const S16: i32 = 1;
const STEREO: i32 = 2;

#[cfg(performous_ch_layout)]
mod layout {
    use super::*;
    enum Layout {}
    // SAFETY: channel descriptors live inside the codec or frame.
    // The fallback frame releases its default layout after the copy.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn performous_av_input_layout(ctx: Handle<'_, CodecContext>) -> Handle<'_, Layout>;
        safe fn performous_av_frame_layout(frame: Handle<'_, Frame>) -> Handle<'_, Layout>;
        safe fn performous_av_channels(layout: Handle<'_, Layout>) -> i32;
        safe fn performous_av_unspecified(layout: Handle<'_, Layout>) -> i32;
        safe fn av_channel_layout_default(layout: Handle<'_, Layout>, channels: i32);
        safe fn av_opt_set_chlayout(
            swr: Handle<'_, Swr>,
            key: CStrPtr<'_>,
            layout: Handle<'_, Layout>,
            flags: i32,
        ) -> i32;
    }
    pub(super) fn input(swr: Handle<'_, Swr>, ctx: Handle<'_, CodecContext>) -> Result<i32> {
        let mut layout = performous_av_input_layout(ctx);
        let fallback;
        if performous_av_unspecified(layout) != 0 {
            let count = performous_av_channels(layout);
            fallback = allocated(av_frame_alloc())?;
            layout = performous_av_frame_layout(fallback.handle());
            av_channel_layout_default(layout, count);
        }
        Ok(av_opt_set_chlayout(swr, c"in_chlayout".into(), layout, 0))
    }
    pub(super) fn output(swr: Handle<'_, Swr>, out: Handle<'_, Frame>) -> i32 {
        let layout = performous_av_frame_layout(out);
        av_channel_layout_default(layout, STEREO);
        av_opt_set_chlayout(swr, c"out_chlayout".into(), layout, 0)
    }
    pub(super) fn channels(frame: Handle<'_, Frame>) -> i32 {
        let layout = performous_av_frame_layout(frame);
        let count = performous_av_channels(layout);
        if performous_av_unspecified(layout) != 0 {
            av_channel_layout_default(layout, count);
        }
        count
    }
}

#[cfg(not(performous_ch_layout))]
mod layout {
    use super::*;
    // SAFETY: older FFmpeg represents the channel layout as a bit mask.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn performous_av_input_channels(ctx: Handle<'_, CodecContext>) -> i32;
        safe fn performous_av_input_mask(ctx: Handle<'_, CodecContext>) -> i64;
        safe fn performous_av_frame_channels(frame: Handle<'_, Frame>) -> i32;
        safe fn performous_av_frame_mask(frame: Handle<'_, Frame>) -> i64;
        safe fn performous_av_set_mask(frame: Handle<'_, Frame>, channels: i32, mask: i64);
        safe fn av_get_default_channel_layout(channels: i32) -> i64;
    }
    pub(super) fn input(swr: Handle<'_, Swr>, ctx: Handle<'_, CodecContext>) -> Result<i32> {
        let mut mask = performous_av_input_mask(ctx);
        if mask == 0 {
            mask = av_get_default_channel_layout(performous_av_input_channels(ctx));
        }
        Ok(av_opt_set_int(swr, c"in_channel_layout".into(), mask, 0))
    }
    pub(super) fn output(swr: Handle<'_, Swr>, out: Handle<'_, Frame>) -> i32 {
        performous_av_set_mask(out, STEREO, 3);
        av_opt_set_int(swr, c"out_channel_layout".into(), 3, 0)
    }
    pub(super) fn channels(frame: Handle<'_, Frame>) -> i32 {
        let count = performous_av_frame_channels(frame);
        if performous_av_frame_mask(frame) == 0 {
            performous_av_set_mask(frame, count, av_get_default_channel_layout(count));
        }
        count
    }
}

impl Decoder<'_> {
    pub(crate) fn resampler(&mut self, rate: i32) -> Result<Resampler> {
        self.context()?;
        let context =
            swr_alloc().ok_or_else(|| Error::other("Cannot create resampling context"))?;
        let output = allocated(av_frame_alloc())?;
        performous_av_set_audio(output.handle(), S16, rate);
        Ok(Resampler { context, output })
    }
    pub(crate) fn set_audio_option(
        &mut self,
        audio: &mut Resampler,
        option: AudioOption,
    ) -> Result<i32> {
        let ctx = self.context()?;
        let swr = audio.context.handle();
        let out = audio.output.handle();
        Ok(match option {
            AudioOption::InputLayout => layout::input(swr, ctx)?,
            AudioOption::OutputLayout => layout::output(swr, out),
            AudioOption::InputRate => av_opt_set_int(
                swr,
                c"in_sample_rate".into(),
                performous_av_audio_rate(ctx).into(),
                0,
            ),
            AudioOption::OutputRate => av_opt_set_int(
                swr,
                c"out_sample_rate".into(),
                performous_av_rate(out).into(),
                0,
            ),
            AudioOption::InputFormat => av_opt_set_sample_fmt(
                swr,
                c"in_sample_fmt".into(),
                performous_av_audio_format(ctx),
                0,
            ),
            AudioOption::OutputFormat => {
                av_opt_set_sample_fmt(swr, c"out_sample_fmt".into(), S16, 0)
            }
            _ => -libc::EINVAL,
        })
    }
    fn audio_frame(&self) -> Result<Handle<'_, Frame>> {
        self.frame
            .as_ref()
            .map(Owner::handle)
            .ok_or_else(|| Error::other("Missing audio frame"))
    }
    pub(crate) fn init_audio(&mut self, audio: &mut Resampler) -> Result<i32> {
        Ok(swr_init(audio.context.handle()))
    }
    pub(crate) fn configure_audio(&mut self, audio: &mut Resampler) -> Result<i32> {
        Ok(swr_config_frame(
            audio.context.handle(),
            audio.output.handle(),
            self.audio_frame()?,
        ))
    }
    pub(crate) fn audio_capacity(&mut self, audio: &mut Resampler) -> Result<i32> {
        Ok(swr_get_out_samples(
            audio.context.handle(),
            performous_av_samples(self.audio_frame()?),
        ))
    }
    pub(crate) fn receive_audio(&mut self, audio: &mut Resampler) -> Result<DecodedFrame> {
        let mut decoded = self.receive(true)?;
        if decoded.result < 0 {
            return Ok(decoded);
        }
        let frame = self.audio_frame()?;
        let channels = layout::channels(frame);
        let format = performous_av_format(frame);
        if channels <= 0
            || av_get_bytes_per_sample(format) == 0
            || performous_av_rate(frame) <= 0
            || decoded.input < 0
            || performous_av_has_data(frame) == 0
        {
            decoded.audio = AudioStatus::Invalid;
        } else if decoded.input > 0 {
            let count = if av_sample_fmt_is_planar(format) != 0 {
                channels
            } else {
                1
            };
            if (0..count).any(|p| performous_av_has_plane(frame, p) == 0) {
                decoded.audio = AudioStatus::MissingPlane;
            } else {
                decoded.capacity = self.audio_capacity(audio)?;
            }
        }
        Ok(decoded)
    }
    pub(crate) fn convert_audio(
        &mut self,
        audio: &mut Resampler,
        stereo: &mut [i16],
    ) -> Result<i32> {
        let frame = self.audio_frame()?;
        if stereo.is_empty()
            || !stereo.len().is_multiple_of(2)
            || size_of_val(stereo) > i32::MAX as usize
        {
            return Err(Error::other("Invalid converted audio frame"));
        }
        let out = audio.output.handle();
        let bytes = size_of_val(stereo) as i32;
        let count = (stereo.len() / 2) as i32;
        performous_av_sample_buffer(out, stereo.into(), bytes, count);
        let result = swr_convert_frame(audio.context.handle(), out, frame);
        let written = performous_av_samples(out);
        performous_av_sample_buffer(out, Samples(std::ptr::null_mut(), PhantomData), 0, written);
        Ok(if result < 0 { result } else { written })
    }
}
