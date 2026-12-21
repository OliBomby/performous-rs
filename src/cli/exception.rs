//! Keep native exception inspection separate from the desktop entry.
//! Only the native executable installs the termination callback.
use super::desktop::abort_with;

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "cli")]
mod ffi {
    enum ExceptionKind {
        Missing,
        Standard,
        Foreign,
    }

    struct NativeException {
        kind: ExceptionKind,
        message: Vec<u8>,
    }

    extern "Rust" {
        fn terminate_native();
        #[cfg(feature = "native-tests")]
        fn exception_message() -> Vec<u8>;
    }

    // SAFETY: Returns a copy of the exception being handled on the
    // calling thread. No pointers to the exception cross the bridge.
    unsafe extern "C++" {
        include!("application.hh");
        fn install_terminate();
        fn active_exception() -> NativeException;
    }
}

pub(super) fn install() {
    ffi::install_terminate();
}

fn exception_message() -> Vec<u8> {
    let exception = ffi::active_exception();
    match exception.kind {
        ffi::ExceptionKind::Missing => {
            b"std::terminate() was called without an active exception.".to_vec()
        }
        ffi::ExceptionKind::Standard => exception.message,
        _ => b"Unknown exception (not derived from std::exception).".to_vec(),
    }
}

fn terminate_native() {
    abort_with(exception_message);
}
