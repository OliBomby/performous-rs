//! Single-stream MPEG-1 camera recording. Closing the recorder drains
//! delayed packets before writing the trailer, including on early exit.
use super::*;
use crate::textures::ffi::{Captured, Recording};
use abistr::CStrPtr;
use std::ffi::CString;

const MPEG1: i32 = 1;
const YUV420P: i32 = 0;
const BGR24: i32 = 3;
const BICUBIC: i32 = 4;
const WRITE: i32 = 2;
const EOF: i32 = -541478725;

#[repr(transparent)]
struct IoSlot<'a>(NonNull<*mut std::ffi::c_void>, PhantomData<&'a Format>);
#[repr(transparent)]
struct Pixels<'a>(*const u8, PhantomData<&'a [u8]>);
#[repr(transparent)]
struct Planes<'a>(*const *mut u8, PhantomData<&'a Frame>);
#[repr(transparent)]
struct Strides<'a>(*const i32, PhantomData<&'a Frame>);

// SAFETY: all handles are private to the recorder thread. There is one
// output stream owned by the muxer. Each frame has the encoder dimensions,
// pixel format and aligned planes. Source pixels are borrowed only during
// scaling. Header and packet functions keep no references to Rust data.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn avcodec_find_encoder(id: i32) -> Option<Handle<'static, Codec>>;
    safe fn avformat_alloc_output_context2(
        result: &mut Option<Owner<Format>>,
        format: Null,
        name: CStrPtr<'_>,
        file: CStrPtr<'_>,
    ) -> i32;
    safe fn avformat_new_stream(
        output: Handle<'_, Format>,
        codec: Null,
    ) -> Option<Handle<'_, Stream>>;
    safe fn performous_av_encoder_fields(
        ctx: Handle<'_, CodecContext>,
        width: i32,
        height: i32,
        format: i32,
        time: Rational,
        gop: i32,
    );
    safe fn performous_av_frame_fields(
        frame: Handle<'_, Frame>,
        width: i32,
        height: i32,
        format: i32,
    );
    safe fn av_frame_get_buffer(frame: Handle<'_, Frame>, alignment: i32) -> i32;
    safe fn avcodec_parameters_from_context(
        params: Handle<'_, Parameters>,
        ctx: Handle<'_, CodecContext>,
    ) -> i32;
    safe fn performous_av_encoder_time_base(ctx: Handle<'_, CodecContext>) -> Rational;
    safe fn performous_av_set_stream_time_base(stream: Handle<'_, Stream>, time: Rational);
    safe fn sws_getContext(
        w: i32,
        h: i32,
        format: i32,
        dw: i32,
        dh: i32,
        dest: i32,
        flags: i32,
        src_filter: Null,
        dst_filter: Null,
        param: Null,
    ) -> Option<Owner<Scaler>>;
    safe fn performous_av_io(output: Handle<'_, Format>) -> IoSlot<'_>;
    safe fn avio_open(slot: IoSlot<'_>, file: CStrPtr<'_>, mode: i32) -> i32;
    safe fn avformat_write_header(output: Handle<'_, Format>, options: Null) -> i32;
    safe fn av_frame_make_writable(frame: Handle<'_, Frame>) -> i32;
    safe fn performous_av_set_pts(frame: Handle<'_, Frame>, pts: i64);
    safe fn performous_av_planes(frame: Handle<'_, Frame>) -> Planes<'_>;
    safe fn performous_av_strides(frame: Handle<'_, Frame>) -> Strides<'_>;
    safe fn sws_scale(
        scaler: Handle<'_, Scaler>,
        source: &[Pixels<'_>; 4],
        strides: &[i32; 4],
        y: i32,
        height: i32,
        dest: Planes<'_>,
        dest_strides: Strides<'_>,
    ) -> i32;
    safe fn avcodec_send_frame(
        encoder: Handle<'_, CodecContext>,
        frame: Option<Handle<'_, Frame>>,
    ) -> i32;
    safe fn avcodec_receive_packet(
        encoder: Handle<'_, CodecContext>,
        packet: Handle<'_, Packet>,
    ) -> i32;
    safe fn av_packet_rescale_ts(
        packet: Handle<'_, Packet>,
        source: Rational,
        destination: Rational,
    );
    safe fn performous_av_stream(
        output: Handle<'_, Format>,
        index: u32,
    ) -> Option<Handle<'_, Stream>>;
    safe fn performous_av_index(stream: Handle<'_, Stream>) -> i32;
    safe fn performous_av_set_index(packet: Handle<'_, Packet>, index: i32);
    safe fn av_interleaved_write_frame(
        output: Handle<'_, Format>,
        packet: Handle<'_, Packet>,
    ) -> i32;
    safe fn av_write_trailer(output: Handle<'_, Format>) -> i32;
    safe fn avio_closep(slot: IoSlot<'_>) -> i32;
}

impl Resource for Format {
    fn release(ptr: NonNull<Self>) {
        // avio_closep also accepts an unopened (null) pb.
        avio_closep(performous_av_io(Handle(ptr, PhantomData)));
        avformat_free_context(ptr);
    }
}

pub(crate) struct Recorder {
    output: Owner<Format>,
    packet: Owner<Packet>,
    frame: Owner<Frame>,
    encoder: Owner<CodecContext>,
    scaler: Owner<Scaler>,
    width: i32,
    height: i32,
}

impl Recorder {
    pub(crate) fn open(options: &Recording) -> Option<Self> {
        let (width, height) = (options.width, options.height);
        if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
            return None;
        }
        let codec = avcodec_find_encoder(MPEG1)?;
        let file = CString::new(&options.file[..]).ok()?;
        let path = file.as_c_str().into();
        let mut output = None;
        if avformat_alloc_output_context2(&mut output, NONE, c"mpeg".into(), path) < 0 {
            return None;
        }
        let output = output?;
        let stream = avformat_new_stream(output.handle(), NONE)?;
        let encoder = avcodec_alloc_context3(codec)?;
        let frame = av_frame_alloc()?;
        let packet = av_packet_alloc()?;
        let time = Rational {
            num: options.rate[1],
            den: options.rate[0],
        };
        performous_av_encoder_fields(encoder.handle(), width, height, YUV420P, time, 12);
        performous_av_frame_fields(frame.handle(), width, height, YUV420P);
        if avcodec_open2(encoder.handle(), codec, NONE) < 0
            || av_frame_get_buffer(frame.handle(), 32) < 0
            || avcodec_parameters_from_context(performous_av_parameters(stream), encoder.handle())
                < 0
        {
            return None;
        }
        performous_av_set_stream_time_base(
            stream,
            performous_av_encoder_time_base(encoder.handle()),
        );
        let scaler = sws_getContext(
            width, height, BGR24, width, height, YUV420P, BICUBIC, NONE, NONE, NONE,
        )?;
        if avio_open(performous_av_io(output.handle()), path, WRITE) < 0
            || avformat_write_header(output.handle(), NONE) < 0
        {
            return None;
        }
        Some(Self {
            output,
            packet,
            frame,
            encoder,
            scaler,
            width,
            height,
        })
    }

    fn encode(&self, image: Option<Handle<'_, Frame>>) -> bool {
        let encoder = self.encoder.handle();
        if avcodec_send_frame(encoder, image) < 0 {
            return false;
        }
        let output = self.output.handle();
        let Some(stream) = performous_av_stream(output, 0) else {
            return false;
        };
        let packet = self.packet.handle();
        loop {
            let code = avcodec_receive_packet(encoder, packet);
            if code < 0 {
                return code == -libc::EAGAIN || code == EOF;
            }
            av_packet_rescale_ts(
                packet,
                performous_av_encoder_time_base(encoder),
                performous_av_stream_time_base(stream),
            );
            performous_av_set_index(packet, performous_av_index(stream));
            if av_interleaved_write_frame(output, packet) < 0 {
                return false;
            }
        }
    }

    pub(crate) fn write_image(
        &mut self,
        image: &Captured<'_>,
        pts: i64,
    ) -> Result<(), &'static str> {
        let frame = self.frame.handle();
        if image.width != self.width as u32
            || image.height != self.height as u32
            || image.stride != self.width as usize * 3
            || image.pixels.len() < image.stride * self.height as usize
            || av_frame_make_writable(frame) < 0
        {
            return Err("Invalid BGR webcam frame");
        }
        let planes = std::array::from_fn(|i| {
            Pixels(
                if i == 0 {
                    image.pixels.as_ptr()
                } else {
                    std::ptr::null()
                },
                PhantomData,
            )
        });
        performous_av_set_pts(frame, pts);
        let rows = sws_scale(
            self.scaler.handle(),
            &planes,
            &[image.stride as i32, 0, 0, 0],
            0,
            self.height,
            performous_av_planes(frame),
            performous_av_strides(frame),
        );
        if rows != self.height || !self.encode(Some(frame)) {
            return Err("Could not write webcam frame");
        }
        Ok(())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.encode(None);
        av_write_trailer(self.output.handle());
    }
}
