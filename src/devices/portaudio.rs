//! PortAudio owns the descriptors between initialization and termination.
//! Copy the device labels while the discovery call still has access.
use super::native::{NativeStream, StreamSpec};
use crate::encoding::ffi::Codecs;
use abistr::CStrPtr;
use std::{ffi::c_int, marker::PhantomData};

// Only the immutable prefix through the channel counts is needed.
#[repr(C)]
struct Device<'a> {
    version: c_int,
    name: CStrPtr<'a>,
    host: c_int,
    inputs: c_int,
    outputs: c_int,
}

#[repr(C)]
struct Host<'a> {
    version: c_int,
    kind: c_int,
    name: CStrPtr<'a>,
    count: c_int,
    default_input: c_int,
    default_output: c_int,
}

#[repr(transparent)]
struct Index<'a>(c_int, PhantomData<&'a Discovery>);

// SAFETY: PortAudio returns null for an unavailable index. The index
// carries the borrow of the main-thread catalog, and neither descriptor
// nor string reference escapes the query. The launcher shuts down the
// library only after dropping the audio session.
#[allow(unsafe_code)]
#[cfg_attr(not(performous_desktop), link(name = "portaudio"))]
unsafe extern "C" {
    safe fn Pa_GetHostApiCount() -> c_int;
    safe fn Pa_HostApiTypeIdToHostApiIndex(kind: c_int) -> c_int;
    safe fn Pa_GetHostApiInfo<'a>(index: Index<'a>) -> Option<&'a Host<'a>>;
    safe fn Pa_HostApiDeviceIndexToDeviceIndex(host: c_int, local: c_int) -> c_int;
    safe fn Pa_GetDeviceInfo<'a>(index: Index<'a>) -> Option<&'a Device<'a>>;
}

pub struct Discovery;

#[derive(Default)]
pub(super) struct Api {
    pub kind: i32,
    pub name: Vec<u8>,
    pub count: i32,
    pub available: bool,
}

#[derive(Default)]
pub(super) struct DeviceInfo {
    pub index: i32,
    pub name: Vec<u8>,
    pub inputs: i32,
    pub outputs: i32,
}

impl Discovery {
    fn index(&self, index: i32) -> Index<'_> {
        Index(index, PhantomData)
    }

    pub(super) fn codecs(&self) -> &Codecs {
        super::native::host_codecs()
    }

    pub(super) fn api_count(&self) -> i32 {
        Pa_GetHostApiCount()
    }

    pub(super) fn api_index(&self, kind: i32) -> i32 {
        // resolve_api checks the enum range before calling PortAudio.
        Pa_HostApiTypeIdToHostApiIndex(kind)
    }

    pub(super) fn describe(&self, index: i32) -> Result<Api, cxx::Exception> {
        let Some(info) = Pa_GetHostApiInfo(self.index(index)) else {
            return Ok(Api::default());
        };
        Ok(Api {
            kind: info.kind,
            name: info.name.to_units().to_vec(),
            count: info.count,
            available: true,
        })
    }

    pub(super) fn device(
        &self,
        api: i32,
        local: i32,
    ) -> Result<DeviceInfo, cxx::Exception> {
        let index = Pa_HostApiDeviceIndexToDeviceIndex(api, local);
        let Some(info) = Pa_GetDeviceInfo(self.index(index)) else {
            return Ok(DeviceInfo::default());
        };
        if info.name.is_null() {
            return Ok(DeviceInfo::default());
        }
        Ok(DeviceInfo {
            index,
            name: info.name.to_units().to_vec(),
            inputs: info.inputs,
            outputs: info.outputs,
        })
    }

    pub(super) fn open_stream(
        &self,
        spec: &StreamSpec,
    ) -> Result<cxx::UniquePtr<NativeStream>, cxx::Exception> {
        super::native::open_native_stream(spec)
    }
}
