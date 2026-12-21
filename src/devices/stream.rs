//! An open stream owns its callback until Pa_CloseStream returns, even
//! when initial output priming or the later abort fails.
use super::{Callback, ffi::StreamSpec};

use safer_ffi::slice;
use std::{
    ffi::{c_double, c_int, c_ulong, c_void},
    sync::OnceLock,
};

#[repr(C)]
struct Parameters {
    index: c_int,
    channels: c_int,
    format: c_ulong,
    latency: c_double,
    host: *mut c_void,
}

impl Parameters {
    fn new(spec: &StreamSpec, channels: i32) -> Option<Self> {
        (channels > 0).then_some(Self {
            index: spec.index,
            channels,
            format: 1, // paFloat32, interleaved
            latency: f64::from(spec.latency),
            host: std::ptr::null_mut(),
        })
    }
}

// Only the first field of State is visible to the C buffer adapter.
// Its functions receive the original pointer back synchronously.
#[repr(C)]
struct Buffers {
    inputs: usize,
    outputs: usize,
    capture: extern "C" fn(&State, slice::Ref<'_, f32>) -> c_int,
    play: extern "C" fn(&State, slice::Mut<'_, f32>) -> c_int,
}
#[repr(C)]
struct State {
    buffers: Buffers,
    callback: OnceLock<Box<Callback>>,
}

impl State {
    fn new(inputs: usize, outputs: usize) -> Self {
        Self {
            buffers: Buffers {
                inputs,
                outputs,
                capture: Self::capture,
                play: Self::play,
            },
            callback: OnceLock::new(),
        }
    }

    extern "C" fn capture(&self, samples: slice::Ref<'_, f32>) -> c_int {
        let Some(callback) = self.callback.get() else {
            return 0;
        };
        callback.receive(&samples);
        1
    }

    extern "C" fn play(&self, mut samples: slice::Mut<'_, f32>) -> c_int {
        let Some(callback) = self.callback.get() else {
            return 0;
        };
        callback.render(&mut samples);
        1
    }
}

#[cfg(not(feature = "native-tests"))]
pub(super) use driver::Stream;

#[cfg(not(feature = "native-tests"))]
mod driver {
    use super::*;
    use crate::devices::ffi::StreamClose;
    use std::{marker::PhantomData, ptr::NonNull, sync::Arc};

    #[repr(transparent)]
    struct Handle(NonNull<c_void>);
    #[repr(transparent)]
    struct Borrowed<'a>(NonNull<c_void>, PhantomData<&'a mut Handle>);
    impl Handle {
        fn borrow(&mut self) -> Borrowed<'_> {
            Borrowed(self.0, PhantomData)
        }
    }

    #[repr(transparent)]
    struct Context(*const c_void);
    type Process = unsafe extern "C" fn(
        *const c_void,
        *mut c_void,
        c_ulong,
        *const c_void,
        c_ulong,
        *mut c_void,
    ) -> c_int;

    // SAFETY: PortAudio copies the parameters on open. The session keeps the
    // Arc allocation stable through close, including any in-flight callbacks.
    // Start and abort borrow a live handle. Only close consumes it. PortAudio
    // owns the static error text independently of the stream and library.
    #[allow(unsafe_code)]
    #[cfg_attr(not(performous_desktop), link(name = "portaudio"))]
    unsafe extern "C" {
        fn performous_audio_buffers(
            input: *const c_void,
            output: *mut c_void,
            frames: c_ulong,
            time: *const c_void,
            flags: c_ulong,
            context: *mut c_void,
        ) -> c_int;
        safe fn Pa_OpenStream(
            stream: &mut Option<Handle>,
            input: Option<&Parameters>,
            output: Option<&Parameters>,
            rate: c_double,
            frames: c_ulong,
            flags: c_ulong,
            process: Process,
            context: Context,
        ) -> c_int;
        safe fn Pa_StartStream(stream: Borrowed<'_>) -> c_int;
        safe fn Pa_AbortStream(stream: Borrowed<'_>) -> c_int;
        safe fn Pa_CloseStream(stream: Handle) -> c_int;
        safe fn Pa_GetErrorText(code: c_int) -> abistr::CStrPtr<'static>;
    }

    fn check(code: i32) -> Result<(), String> {
        if code == 0 {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(Pa_GetErrorText(code).to_units()).into_owned())
        }
    }

    pub(in crate::devices) struct Stream {
        handle: Option<Handle>,
        state: Arc<State>,
    }

    impl Stream {
        pub(in crate::devices) fn open(spec: &StreamSpec) -> Result<Self, String> {
            let state = Arc::new(State::new(spec.inputs as usize, spec.outputs as usize));
            let input = Parameters::new(spec, spec.inputs);
            let output = Parameters::new(spec, spec.outputs);
            let mut handle = None;
            check(Pa_OpenStream(
                &mut handle,
                input.as_ref(),
                output.as_ref(),
                f64::from(spec.rate),
                0,
                spec.flags.into(),
                performous_audio_buffers,
                Context(Arc::as_ptr(&state).cast()),
            ))?;
            Ok(Self { handle, state })
        }

        pub(in crate::devices) fn is_null(&self) -> bool {
            self.handle.is_none()
        }

        pub(in crate::devices) fn start(&mut self, callback: Box<Callback>) -> Result<(), String> {
            let handle = self.handle.as_mut().expect("opened stream");
            // PortAudio can request output synchronously before start returns.
            self.state
                .callback
                .set(callback)
                .map_err(|_| "Stream already started")?;
            check(Pa_StartStream(handle.borrow()))
        }

        pub(in crate::devices) fn stop(&mut self) -> Result<(), String> {
            check(Pa_AbortStream(
                self.handle.as_mut().expect("opened stream").borrow(),
            ))
        }

        pub(in crate::devices) fn close(&mut self) -> StreamClose<'_> {
            let handle = self.handle.take().expect("opened stream");
            let id = handle.0.as_ptr() as usize;
            let code = Pa_CloseStream(handle);
            let message = if code == 0 {
                &[][..]
            } else {
                Pa_GetErrorText(code).to_units()
            };
            StreamClose { id, code, message }
        }
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            if let Some(handle) = self.handle.take() {
                Pa_CloseStream(handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::{Output, capture};
    use std::sync::Arc;

    #[test]
    fn mono_capture_and_stereo_playback_use_interleaved_float_parameters() {
        let spec = StreamSpec {
            index: 7,
            inputs: 1,
            outputs: 2,
            rate: 48000,
            latency: 0.015,
            flags: 8,
        };
        assert!(Parameters::new(&spec, 0).is_none());
        for channels in [spec.inputs, spec.outputs] {
            let params = Parameters::new(&spec, channels).unwrap();
            assert_eq!(params.index, 7);
            assert_eq!(params.channels, channels);
            assert_eq!(params.format, 1);
            assert_eq!(params.latency, f64::from(spec.latency));
            assert!(params.host.is_null());
        }
    }

    #[test]
    fn callback_is_available_during_priming_and_released_after_close() {
        let state = State::new(1, 2);
        let input = [0.125; 13];
        let mut output = [0.5; 26];
        assert_eq!((state.buffers.capture)(&state, input.as_slice().into()), 0);
        let bus = Arc::new(Output::default());
        let observer = Arc::downgrade(&bus);
        assert!(
            state
                .callback
                .set(Box::new(Callback::new(48000., capture(1), Some(bus))))
                .is_ok()
        );
        assert_eq!((state.buffers.capture)(&state, input.as_slice().into()), 1);
        assert_eq!(
            (state.buffers.play)(&state, output.as_mut_slice().into()),
            1
        );
        assert_eq!(output, [0.; 26]);
        assert!(observer.upgrade().is_some());
        drop(state);
        assert!(observer.upgrade().is_none());
    }
}
