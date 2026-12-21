//! FFmpeg objects never leave the worker which opens them. Native layout
//! is private to the installed FFmpeg headers, including across major versions.
use std::{marker::PhantomData, ptr::NonNull};

pub(crate) mod camera;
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
#[cfg(all(windows, performous_avdevice))]
use resource;
resource!(Frame, av_frame_free);
resource!(Packet, av_packet_free);
resource!(CodecContext, avcodec_free_context);
enum Codec {}
enum Stream {}
enum Parameters {}
enum Format {}
enum Scaler {}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rational {
    num: i32,
    den: i32,
}

#[repr(transparent)]
struct Null(*mut std::ffi::c_void);
const NONE: Null = Null(std::ptr::null_mut());

// SAFETY: FFmpeg allocators transfer exclusive ownership. A codec is a
// static descriptor. Stream parameters are borrowed from the format.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn av_frame_alloc() -> Option<Owner<Frame>>;
    safe fn av_packet_alloc() -> Option<Owner<Packet>>;
    safe fn avcodec_alloc_context3(codec: Handle<'_, Codec>) -> Option<Owner<CodecContext>>;
    safe fn avcodec_open2(
        ctx: Handle<'_, CodecContext>,
        codec: Handle<'_, Codec>,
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
