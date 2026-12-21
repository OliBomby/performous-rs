//! Real readers own FFmpeg on the worker. Native tests can intercept a
//! request with a scripted input and inject errors at individual calls.
#![cfg_attr(not(performous_desktop), allow(unused_variables, dead_code))]
use super::{DecoderStop, ffi};
use std::ffi::CStr;
#[cfg(any(not(performous_avdevice), feature = "native-tests"))]
use std::io::Error;
use std::io::Result;

pub(super) enum Codec<'a> {
    #[cfg(performous_desktop)]
    Live(crate::av::Decoder<'a>),
    #[cfg(feature = "native-tests")]
    Script(cxx::UniquePtr<ffi::Codec<'a>>),
    #[cfg(not(any(performous_desktop, feature = "native-tests")))]
    Unavailable(&'a std::convert::Infallible),
}

macro_rules! converter {
    ($name:ident) => {
        pub(super) enum $name {
            #[cfg(performous_desktop)]
            Live(crate::av::$name),
            #[cfg(feature = "native-tests")]
            Script(cxx::UniquePtr<ffi::$name>),
            #[cfg(not(any(performous_desktop, feature = "native-tests")))]
            Unavailable,
        }
    };
}
converter!(Resampler);
converter!(VideoScaler);

// All scripted objects stay pinned. Only the test adapter has a
// fallible C++ boundary. The reader handles both as ordinary I/O errors.
macro_rules! operation {
    ($name:ident($($arg:ident:$ty:ty),*) -> $out:ty) => {
        pub(super) fn $name(&mut self, $($arg:$ty),*) -> Result<$out> {
            match self {
                #[cfg(performous_desktop)]
                Self::Live(driver) => driver.$name($($arg),*),
                #[cfg(feature="native-tests")]
                Self::Script(driver) => driver.pin_mut().$name($($arg),*).map_err(Error::other),
                #[cfg(not(any(performous_desktop,feature="native-tests")))]
                Self::Unavailable(never)=>match **never {},
            }
        }
    };
}

macro_rules! conversion {
    ($name:ident($converter:ident $(,$arg:ident:$ty:ty)*) -> $out:ty) => {
        pub(super) fn $name(&mut self, converter:&mut $converter, $($arg:$ty),*) -> Result<$out> {
            match (self,converter) {
                #[cfg(performous_desktop)]
                (Self::Live(driver),$converter::Live(state)) => driver.$name(state,$($arg),*),
                #[cfg(feature="native-tests")]
                (Self::Script(driver),$converter::Script(state)) => driver.pin_mut().$name(state.pin_mut(),$($arg),*).map_err(Error::other),
                #[cfg(not(any(performous_desktop,feature="native-tests")))]
                (Self::Unavailable(never),_) => match **never {},
                #[cfg(all(performous_desktop,feature="native-tests"))]
                _ => Err(Error::other("Mismatched conversion context")),
            }
        }
    };
}

impl<'a> Codec<'a> {
    pub(super) fn file(filename: &'a CStr, stop: &'a DecoderStop) -> Result<Self> {
        #[cfg(feature = "native-tests")]
        {
            let script =
                ffi::make_codec(filename.to_bytes_with_nul(), stop).map_err(Error::other)?;
            if !script.is_null() {
                return Ok(Self::Script(script));
            }
        }
        #[cfg(performous_desktop)]
        return Ok(Self::Live(crate::av::Decoder::file(filename, stop)));
        #[cfg(not(performous_desktop))]
        Err(Error::other(
            "Opening media requires the Performous desktop build",
        ))
    }

    pub(super) fn camera(
        stop: &'a DecoderStop,
        driver: &str,
        path: &str,
        size: &str,
    ) -> Result<Self> {
        #[cfg(performous_avdevice)]
        {
            crate::av::camera::register();
            Ok(Self::Live(crate::av::Decoder::camera(
                stop, driver, path, size,
            )?))
        }
        #[cfg(not(performous_avdevice))]
        {
            let _ = (stop, driver, path, size);
            Err(Error::other("Camera input unavailable"))
        }
    }

    pub(super) fn camera_mode(&self, mode: &mut ffi::CameraMode) -> Result<()> {
        match self {
            #[cfg(performous_desktop)]
            Self::Live(driver) => driver.camera_mode(mode),
            #[cfg(any(not(performous_desktop), feature = "native-tests"))]
            _ => Err(Error::other("Camera is closed")),
        }
    }

    operation!(open_input() -> i32);
    operation!(discover_streams() -> i32);
    operation!(probe(video: bool) -> ffi::StreamInfo<'_>);
    operation!(copy_parameters() -> i32);
    operation!(activate(generate_pts: bool) -> i32);
    operation!(read_packet() -> ffi::EncodedPacket);
    operation!(send_packet(drain: bool) -> i32);
    operation!(seek_backward(timestamp: i64) -> i32);
    operation!(flush() -> ());
    operation!(receive_video() -> ffi::DecodedFrame);

    pub(super) fn gain_tags(&self) -> Result<ffi::GainTags<'_>> {
        match self {
            #[cfg(performous_desktop)]
            Self::Live(driver) => driver.gain_tags(),
            #[cfg(feature = "native-tests")]
            Self::Script(driver) => driver.gain_tags().map_err(Error::other),
            #[cfg(not(any(performous_desktop, feature = "native-tests")))]
            Self::Unavailable(never) => match **never {},
        }
    }
    pub(super) fn duration_micros(&self) -> i64 {
        match self {
            #[cfg(performous_desktop)]
            Self::Live(driver) => driver.duration_micros(),
            #[cfg(feature = "native-tests")]
            Self::Script(driver) => driver.duration_micros(),
            #[cfg(not(any(performous_desktop, feature = "native-tests")))]
            Self::Unavailable(never) => match **never {},
        }
    }
    pub(super) fn error_details(&self, code: i32) -> ffi::ErrorDetails<'_> {
        match self {
            #[cfg(performous_desktop)]
            Self::Live(driver) => driver.error_details(code),
            #[cfg(feature = "native-tests")]
            Self::Script(driver) => driver.error_details(code),
            #[cfg(not(any(performous_desktop, feature = "native-tests")))]
            Self::Unavailable(never) => match **never {},
        }
    }
    #[cfg(feature = "native-tests")]
    pub(super) fn capture_diagnostic(
        &self,
        level: crate::logging::ffi::Level,
        message: &[u8],
    ) -> Result<bool> {
        match self {
            Self::Script(driver) => driver
                .capture_diagnostic(level, message)
                .map_err(Error::other),
            #[cfg(performous_desktop)]
            Self::Live(_) => Ok(false),
        }
    }
    pub(super) fn resampler(&mut self, rate: i32) -> Result<Resampler> {
        match self {
            #[cfg(performous_desktop)]
            Self::Live(driver) => driver.resampler(rate).map(Resampler::Live),
            #[cfg(feature = "native-tests")]
            Self::Script(driver) => {
                let state = driver.pin_mut().resampler(rate).map_err(Error::other)?;
                if state.is_null() {
                    return Err(Error::other("Cannot create resampling context"));
                }
                Ok(Resampler::Script(state))
            }
            #[cfg(not(any(performous_desktop, feature = "native-tests")))]
            Self::Unavailable(never) => match **never {},
        }
    }
    pub(super) fn video_scaler(&self) -> Result<VideoScaler> {
        match self {
            #[cfg(performous_desktop)]
            Self::Live(driver) => driver.video_scaler().map(VideoScaler::Live),
            #[cfg(feature = "native-tests")]
            Self::Script(driver) => {
                let state = driver.video_scaler().map_err(Error::other)?;
                if state.is_null() {
                    return Err(Error::other("Cannot initialize video conversion"));
                }
                Ok(VideoScaler::Script(state))
            }
            #[cfg(not(any(performous_desktop, feature = "native-tests")))]
            Self::Unavailable(never) => match **never {},
        }
    }
    conversion!(set_audio_option(Resampler, option: ffi::AudioOption) -> i32);
    conversion!(init_audio(Resampler)->i32);
    conversion!(configure_audio(Resampler)->i32);
    conversion!(audio_capacity(Resampler)->i32);
    conversion!(receive_audio(Resampler)->ffi::DecodedFrame);
    conversion!(convert_audio(Resampler, stereo: &mut [i16]) -> i32);
    conversion!(convert_video(VideoScaler, pixels: &mut [u8], stride: u32) -> i32);
}
