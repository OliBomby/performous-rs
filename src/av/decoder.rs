//! FFmpeg demux and decode on one reader thread. File and camera inputs
//! share the packet, frame and interrupt lifetimes.
use super::*;
use crate::playback::{
    DecoderStop,
    types::{
        AudioOption, AudioStatus, CameraMode, DecodedFrame, EncodedPacket, ErrorDetails, GainTags,
        LibraryVersions, StreamInfo, Track,
    },
};
use abistr::CStrPtr;
use std::ffi::{CStr, CString};
use std::io::{Error, Result};

mod audio;
pub(crate) use audio::Resampler;
mod video;
pub(crate) use video::VideoScaler;

resource!(Dictionary, av_dict_free);
resource!(Input, avformat_close_input);
enum Entry {}

// SAFETY: the decoder borrows its stop token through format close. The
// callback reads only that atomic, including during blocked open/read calls.
// Stream, dictionary and descriptor accesses borrow the owning input.
// FFmpeg clears an input slot on failed open. Error text is written into
// a fixed AV_ERROR_MAX_STRING_SIZE buffer.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn performous_av_built(versions: &mut [u32; 5]);
    safe fn avutil_version() -> u32;
    safe fn avcodec_version() -> u32;
    safe fn avformat_version() -> u32;
    safe fn swresample_version() -> u32;
    safe fn swscale_version() -> u32;
    safe fn av_log_set_level(level: i32);
    safe fn avformat_alloc_context() -> Option<Owner<Input>>;
    safe fn performous_av_interrupt(
        ctx: Handle<'_, Input>,
        callback: extern "C" fn(&DecoderStop) -> i32,
        stop: &DecoderStop,
    );
    safe fn av_dict_set(
        dict: &mut Option<Owner<Dictionary>>,
        key: CStrPtr<'_>,
        value: CStrPtr<'_>,
        flags: i32,
    ) -> i32;
    safe fn avformat_open_input(
        ctx: &mut Option<Owner<Input>>,
        path: CStrPtr<'_>,
        driver: Option<Handle<'_, Driver>>,
        options: &mut Option<Owner<Dictionary>>,
    ) -> i32;
    safe fn avformat_find_stream_info(input: Handle<'_, Input>, options: Null) -> i32;
    safe fn av_find_best_stream(
        input: Handle<'_, Input>,
        media: i32,
        wanted: i32,
        related: i32,
        codec: &mut Option<Handle<'static, Codec>>,
        flags: i32,
    ) -> i32;
    safe fn performous_av_codec_id(codec: Handle<'_, Codec>) -> i32;
    safe fn performous_av_name(input: Handle<'_, Input>) -> CStrPtr<'_>;
    safe fn avcodec_parameters_to_context(
        ctx: Handle<'_, CodecContext>,
        params: Handle<'_, Parameters>,
    ) -> i32;
    safe fn performous_av_format_flags(input: Handle<'_, Input>, mask: i32);
    safe fn performous_av_workaround(ctx: Handle<'_, CodecContext>, flags: i32);
    safe fn performous_av_duration(input: Handle<'_, Input>) -> i64;
    safe fn performous_av_file_metadata(input: Handle<'_, Input>)
    -> Option<Handle<'_, Dictionary>>;
    safe fn performous_av_metadata(stream: Handle<'_, Stream>) -> Option<Handle<'_, Dictionary>>;
    safe fn av_dict_get<'a>(
        dict: Handle<'a, Dictionary>,
        key: CStrPtr<'_>,
        previous: Null,
        flags: i32,
    ) -> Option<Handle<'a, Entry>>;
    safe fn performous_av_value(entry: Handle<'_, Entry>) -> CStrPtr<'_>;
    safe fn performous_av_replay(stream: Handle<'_, Stream>) -> safer_ffi::slice::Ref<'_, u8>;
    safe fn av_strerror(code: i32, message: &mut [u8; 64], size: usize) -> i32;
    safe fn av_packet_unref(packet: Handle<'_, Packet>);
    safe fn av_read_frame(input: Handle<'_, Input>, packet: Handle<'_, Packet>) -> i32;
    safe fn performous_av_dts(packet: Handle<'_, Packet>) -> i64;
    safe fn performous_av_packet_index(packet: Handle<'_, Packet>) -> i32;
    safe fn performous_av_packet_flags(packet: Handle<'_, Packet>) -> i32;
    safe fn avcodec_send_packet(
        ctx: Handle<'_, CodecContext>,
        packet: Option<Handle<'_, Packet>>,
    ) -> i32;
    safe fn av_seek_frame(input: Handle<'_, Input>, index: i32, timestamp: i64, flags: i32) -> i32;
    safe fn avcodec_flush_buffers(ctx: Handle<'_, CodecContext>);
    safe fn avcodec_receive_frame(ctx: Handle<'_, CodecContext>, frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_codec_type(ctx: Handle<'_, CodecContext>) -> i32;
    safe fn performous_av_start(stream: Handle<'_, Stream>) -> i64;
    safe fn performous_av_pts(frame: Handle<'_, Frame>) -> i64;
    safe fn performous_av_width(frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_height(frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_format(frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_samples(frame: Handle<'_, Frame>) -> i32;
}

pub(crate) fn library_versions() -> LibraryVersions {
    let mut versions = LibraryVersions::default();
    performous_av_built(&mut versions.built);
    versions.running = [
        avutil_version(),
        avcodec_version(),
        avformat_version(),
        swresample_version(),
        swscale_version(),
    ];
    versions
}

extern "C" fn stopped(stop: &DecoderStop) -> i32 {
    i32::from(stop.stopped())
}

pub(crate) struct Decoder<'a> {
    frame: Option<Owner<Frame>>,
    packet: Option<Owner<Packet>>,
    context: Option<Owner<CodecContext>>,
    input: Option<Owner<Input>>,
    index: i32,
    path: std::borrow::Cow<'a, CStr>,
    stop: &'a DecoderStop,
    driver: Option<CString>,
    size: Option<CString>,
}

fn allocated<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| Error::other("std::bad_alloc"))
}
fn closed() -> Error {
    Error::other("Decoder is closed")
}

impl<'a> Decoder<'a> {
    pub(crate) fn file(path: &'a CStr, stop: &'a DecoderStop) -> Self {
        Self {
            frame: None,
            packet: None,
            context: None,
            input: None,
            index: -1,
            path: path.into(),
            stop,
            driver: None,
            size: None,
        }
    }

    pub(crate) fn camera(
        stop: &'a DecoderStop,
        driver: &str,
        path: &str,
        size: &str,
    ) -> Result<Self> {
        Ok(Self {
            path: CString::new(path)?.into(),
            driver: Some(CString::new(driver)?),
            size: (!size.is_empty()).then(|| CString::new(size)).transpose()?,
            ..Self::file(c"", stop)
        })
    }

    fn input(&self) -> Result<Handle<'_, Input>> {
        Ok(self.input.as_ref().ok_or_else(closed)?.handle())
    }
    fn context(&self) -> Result<Handle<'_, CodecContext>> {
        Ok(self.context.as_ref().ok_or_else(closed)?.handle())
    }
    fn stream(&self) -> Result<Handle<'_, Stream>> {
        let input = self.input()?;
        performous_av_stream(Handle(input.0.cast(), PhantomData), self.index as u32)
            .ok_or_else(closed)
    }
    pub(crate) fn open_input(&mut self) -> Result<i32> {
        if self.input.is_some() {
            return Err(Error::other("Decoder already open"));
        }
        av_log_set_level(16);
        let driver = if let Some(name) = &self.driver {
            let Some(driver) = av_find_input_format(name.as_c_str().into()) else {
                return Ok(-0x4d4544f8);
            };
            Some(driver)
        } else {
            None
        };
        let Some(input) = avformat_alloc_context() else {
            return Ok(-libc::ENOMEM);
        };
        performous_av_interrupt(input.handle(), stopped, self.stop);
        let mut options = None;
        if let Some(size) = &self.size {
            av_dict_set(
                &mut options,
                c"video_size".into(),
                size.as_c_str().into(),
                0,
            );
        }
        self.input = Some(input);
        Ok(avformat_open_input(
            &mut self.input,
            self.path.as_ref().into(),
            driver,
            &mut options,
        ))
    }
    pub(crate) fn discover_streams(&mut self) -> Result<i32> {
        Ok(avformat_find_stream_info(self.input()?, NONE))
    }
    pub(crate) fn probe(&mut self, video: bool) -> Result<StreamInfo<'_>> {
        let mut codec = None;
        let index = av_find_best_stream(self.input()?, i32::from(!video), -1, -1, &mut codec, 0);
        if index < 0 {
            return Ok(StreamInfo {
                format: "",
                h264: false,
                track: Track {
                    index,
                    end: 0,
                    again: 0,
                    input_changed: 0,
                },
            });
        }
        let codec = codec.ok_or_else(closed)?;
        self.index = index;
        self.context = Some(allocated(avcodec_alloc_context3(codec))?);
        Ok(StreamInfo {
            format: performous_av_name(self.input()?)
                .to_str()
                .unwrap_or_default(),
            h264: performous_av_codec_id(codec) == 27,
            track: Track {
                index,
                end: -541478725,
                again: -libc::EAGAIN,
                input_changed: -0x636e6701,
            },
        })
    }
    pub(crate) fn copy_parameters(&mut self) -> Result<i32> {
        Ok(avcodec_parameters_to_context(
            self.context()?,
            performous_av_parameters(self.stream()?),
        ))
    }
    pub(crate) fn activate(&mut self, generate_pts: bool) -> Result<i32> {
        let ctx = self.context()?;
        if generate_pts {
            performous_av_format_flags(self.input()?, 1);
        }
        let code = avcodec_open2(ctx, None, NONE);
        if code >= 0 {
            performous_av_workaround(ctx, 1);
        }
        Ok(code)
    }
    pub(crate) fn duration_micros(&self) -> i64 {
        self.input()
            .map_or(0, |input| performous_av_duration(input))
    }
    pub(crate) fn metadata(&self, key: &'static CStr) -> Result<&[u8]> {
        let dictionaries = [
            performous_av_metadata(self.stream()?),
            performous_av_file_metadata(self.input()?),
        ];
        Ok(dictionaries
            .into_iter()
            .flatten()
            .find_map(|dict| av_dict_get(dict, key.into(), NONE, 0))
            .map(|entry| performous_av_value(entry).to_units())
            .unwrap_or_default())
    }
    pub(crate) fn gain_tags(&self) -> Result<GainTags<'_>> {
        Ok(GainTags {
            r128: self.metadata(c"R128_TRACK_GAIN")?,
            replay: performous_av_replay(self.stream()?).as_slice(),
            track_gain: self.metadata(c"REPLAYGAIN_TRACK_GAIN")?,
            track_peak: self.metadata(c"REPLAYGAIN_TRACK_PEAK")?,
        })
    }
    pub(crate) fn error_details(&self, code: i32) -> ErrorDetails<'_> {
        let mut message = [0; 64];
        av_strerror(code, &mut message, 64);
        ErrorDetails {
            path: self.path.to_bytes(),
            message,
        }
    }
    pub(crate) fn read_packet(&mut self) -> Result<EncodedPacket> {
        if self.packet.is_none() {
            self.packet = Some(allocated(av_packet_alloc())?);
        }
        let packet = self.packet.as_ref().expect("allocated").handle();
        av_packet_unref(packet);
        let code = av_read_frame(self.input()?, packet);
        if code < 0 {
            return Ok(EncodedPacket {
                dts: 0,
                stream: code,
                keyframe: false,
            });
        }
        Ok(EncodedPacket {
            dts: performous_av_dts(packet),
            stream: performous_av_packet_index(packet),
            keyframe: performous_av_packet_flags(packet) & 1 != 0,
        })
    }
    pub(crate) fn send_packet(&mut self, drain: bool) -> Result<i32> {
        let packet = self
            .packet
            .as_ref()
            .map(Owner::handle)
            .filter(|&p| drain || performous_av_packet_index(p) == self.index)
            .ok_or_else(|| Error::other("Missing packet"))?;
        Ok(avcodec_send_packet(
            self.context()?,
            (!drain).then_some(packet),
        ))
    }
    pub(crate) fn seek_backward(&mut self, timestamp: i64) -> Result<i32> {
        self.context()?;
        Ok(av_seek_frame(self.input()?, -1, timestamp, 1))
    }
    pub(crate) fn flush(&mut self) -> Result<()> {
        avcodec_flush_buffers(self.context()?);
        Ok(())
    }
    fn receive(&mut self, audio: bool) -> Result<DecodedFrame> {
        if performous_av_codec_type(self.context()?) != i32::from(audio) {
            return Err(Error::other("Wrong decoder type"));
        }
        if self.frame.is_none() {
            self.frame = Some(allocated(av_frame_alloc())?);
        }
        let frame = self.frame.as_ref().expect("allocated").handle();
        let result = avcodec_receive_frame(self.context()?, frame);
        let mut decoded = DecodedFrame {
            result,
            pts: 0,
            start: 0,
            numerator: 0,
            denominator: 0,
            width: 0,
            height: 0,
            input: 0,
            capacity: 0,
            audio: AudioStatus::Ready,
            pixel_format: 0,
        };
        if result >= 0 {
            let stream = self.stream()?;
            let time = performous_av_stream_time_base(stream);
            decoded.pts = performous_av_pts(frame);
            decoded.start = performous_av_start(stream);
            decoded.numerator = time.num;
            decoded.denominator = time.den;
            decoded.width = performous_av_width(frame);
            decoded.height = performous_av_height(frame);
            decoded.input = performous_av_samples(frame);
            if !audio {
                decoded.pixel_format = performous_av_format(frame);
            }
        }
        Ok(decoded)
    }
}
