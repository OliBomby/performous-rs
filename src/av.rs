//! FFmpeg objects never leave the worker which opens them. Native layout
//! is private to the installed FFmpeg headers, including across major versions.
use std::{marker::PhantomData, ptr::NonNull};

pub(crate) mod camera;
mod decoder;
pub(crate) use decoder::{Decoder, Resampler, VideoScaler, library_versions};
mod recorder;
pub(crate) use recorder::Recorder;

trait Resource: Sized {
    fn release(ptr: NonNull<Self>);
}

// An owning handle can be returned from C or filled through a C out
// parameter. The nullable representation is a single pointer in both cases.
#[repr(transparent)]
struct Owner<T: Resource>(NonNull<T>);
impl<T: Resource> Drop for Owner<T> {
    fn drop(&mut self) {
        T::release(self.0);
    }
}

#[repr(transparent)]
struct Handle<'a, T>(NonNull<T>, PhantomData<&'a T>);
impl<T> Copy for Handle<'_, T> {}
impl<T> Clone for Handle<'_, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Resource> Owner<T> {
    fn handle(&self) -> Handle<'_, T> {
        Handle(self.0, PhantomData)
    }
}

macro_rules! resource {
    ($name:ident, $free:ident) => {
        enum $name {}
        impl Resource for $name {
            fn release(ptr: NonNull<Self>) {
                // SAFETY: this is the matching FFmpeg destructor. The sole
                // owner is being dropped, and FFmpeg clears its local slot.
                #[allow(unsafe_code)]
                unsafe extern "C" {
                    safe fn $free(ptr: &mut Option<NonNull<$name>>);
                }
                $free(&mut Some(ptr));
            }
        }
    };
}
use resource;
resource!(Frame, av_frame_free);
resource!(Packet, av_packet_free);
resource!(CodecContext, avcodec_free_context);
enum Codec {}
enum Stream {}
enum Parameters {}
enum Format {}
enum Driver {}
enum Scaler {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rational {
    num: i32,
    den: i32,
}

#[repr(transparent)]
struct Null(*mut std::ffi::c_void);
#[repr(transparent)]
struct Pixels<'a>(*mut u8, PhantomData<&'a [u8]>);
#[repr(transparent)]
struct Planes<'a>(*const *mut u8, PhantomData<&'a Frame>);
#[repr(transparent)]
struct Strides<'a>(*const i32, PhantomData<&'a Frame>);
impl<'a> From<&'a [Pixels<'a>; 4]> for Planes<'a> {
    fn from(p: &'a [Pixels<'a>; 4]) -> Self {
        Self(p.as_ptr().cast(), PhantomData)
    }
}
impl<'a> From<&'a [i32; 4]> for Strides<'a> {
    fn from(p: &'a [i32; 4]) -> Self {
        Self(p.as_ptr(), PhantomData)
    }
}

const NONE: Null = Null(std::ptr::null_mut());

// SAFETY: FFmpeg allocators transfer exclusive ownership. A codec is a
// static descriptor. Stream parameters are borrowed from the format.
#[allow(unsafe_code)]
unsafe extern "C" {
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
    safe fn performous_av_planes(frame: Handle<'_, Frame>) -> Planes<'_>;
    safe fn performous_av_strides(frame: Handle<'_, Frame>) -> Strides<'_>;
    safe fn sws_scale(
        scaler: Handle<'_, Scaler>,
        source: Planes<'_>,
        strides: Strides<'_>,
        y: i32,
        height: i32,
        dest: Planes<'_>,
        dest_strides: Strides<'_>,
    ) -> i32;
    safe fn performous_av_stream(
        output: Handle<'_, Format>,
        index: u32,
    ) -> Option<Handle<'_, Stream>>;
    safe fn performous_av_index(stream: Handle<'_, Stream>) -> i32;
    safe fn av_find_input_format(name: abistr::CStrPtr<'_>) -> Option<Handle<'static, Driver>>;
    safe fn av_frame_alloc() -> Option<Owner<Frame>>;
    safe fn av_packet_alloc() -> Option<Owner<Packet>>;
    safe fn avcodec_alloc_context3(codec: Handle<'_, Codec>) -> Option<Owner<CodecContext>>;
    safe fn avcodec_open2(
        ctx: Handle<'_, CodecContext>,
        codec: Option<Handle<'_, Codec>>,
        options: Null,
    ) -> i32;
    safe fn avformat_free_context(ctx: NonNull<Format>);
    safe fn sws_freeContext(scaler: NonNull<Scaler>);
    safe fn performous_av_parameters(stream: Handle<'_, Stream>) -> Handle<'_, Parameters>;
    safe fn performous_av_stream_time_base(stream: Handle<'_, Stream>) -> Rational;
}

impl Resource for Scaler {
    fn release(ptr: NonNull<Self>) {
        sws_freeContext(ptr);
    }
}
