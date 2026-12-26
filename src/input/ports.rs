//! Copy driver names before another device call can invalidate them.
//! Profiles match the original bytes, including names outside UTF-8.
use abistr::CStrPtr;

#[derive(Default)]
pub struct DeviceName {
    pub present: bool,
    pub bytes: Vec<u8>,
}

impl From<CStrPtr<'_>> for DeviceName {
    fn from(name: CStrPtr<'_>) -> Self {
        Self {
            present: !name.is_null(),
            bytes: name.to_units().to_vec(),
        }
    }
}

#[derive(Default)]
pub struct PortInfo {
    pub valid: bool,
    pub input: bool,
    pub opened: bool,
    pub name: DeviceName,
}

pub struct MidiRead {
    pub count: i32,
    pub message: u32,
    pub timestamp: u32,
}

pub(crate) fn joystick_name(joystick: &sdl2::joystick::Joystick) -> DeviceName {
    use sdl2::joystick::Joystick;
    use std::{ffi::c_void, marker::PhantomData, ptr::NonNull};

    #[repr(transparent)]
    struct Instance<'a>(i32, PhantomData<&'a Joystick>);
    #[repr(transparent)]
    struct Handle<'a>(NonNull<c_void>, PhantomData<&'a Joystick>);

    // SAFETY: the owner keeps the SDL handle open on this thread. Look it
    // up by instance ID, never by enumeration slot. SDL lends a nullable
    // C string, copied here while that same joystick is still borrowed.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn SDL_JoystickFromInstanceID<'a>(id: Instance<'a>) -> Option<Handle<'a>>;
        safe fn SDL_JoystickName<'a>(handle: Handle<'a>) -> CStrPtr<'a>;
    }

    fn instance(joystick: &Joystick) -> Instance<'_> {
        Instance(joystick.instance_id() as i32, PhantomData)
    }

    SDL_JoystickFromInstanceID(instance(joystick))
        .map(|handle| DeviceName::from(SDL_JoystickName(handle)))
        .unwrap_or_default()
}

#[cfg(performous_portmidi)]
mod midi {
    use super::{CStrPtr, MidiRead, PortInfo};
    use std::{
        ffi::{c_int, c_void},
        marker::PhantomData,
        ptr::NonNull,
        rc::Rc,
        sync::{Mutex, MutexGuard},
    };

    // The device information prefix is common to both PortMidi versions.
    // Later versions append is_virtual, which the game does not use.
    #[repr(C)]
    struct Info<'a> {
        version: c_int,
        interface: CStrPtr<'a>,
        name: CStrPtr<'a>,
        input: c_int,
        output: c_int,
        opened: c_int,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Event {
        message: u32,
        timestamp: i32,
    }

    #[repr(transparent)]
    struct Device<'a>(c_int, PhantomData<&'a PortMidi>);
    #[repr(transparent)]
    struct Stream(NonNull<c_void>);
    #[repr(transparent)]
    struct Borrowed<'a>(NonNull<c_void>, PhantomData<&'a mut Stream>);
    impl Stream {
        fn borrow(&mut self) -> Borrowed<'_> {
            Borrowed(self.0, PhantomData)
        }
    }

    #[repr(transparent)]
    struct Defaults(*mut c_void);
    const DEFAULTS: Defaults = Defaults(std::ptr::null_mut());

    #[repr(i32)]
    enum ReadCount {
        One = 1,
    }
    #[repr(i32)]
    enum Capacity {
        Events = 1024,
    }

    extern "C" fn milliseconds(_: *mut c_void) -> i32 {
        (crate::animation::steady_ticks() / 1_000_000) as i32
    }

    // SAFETY: the single library owner serializes all PortMidi calls.
    // Info borrows its strings from the enumerated device until the next
    // driver change. The clock callback ignores its null context.
    // An open stream is uniquely owned, borrowed for a single event per
    // read and consumed by close before the final library lease expires.
    #[allow(unsafe_code)]
    unsafe extern "C" {
        safe fn Pm_Initialize() -> c_int;
        safe fn Pm_Terminate() -> c_int;
        safe fn Pm_CountDevices() -> c_int;
        safe fn Pm_GetDeviceInfo<'a>(device: Device<'a>) -> Option<&'a Info<'a>>;
        safe fn Pm_OpenInput(
            stream: &mut Option<Stream>,
            device: Device<'_>,
            driver: Defaults,
            capacity: Capacity,
            clock: Option<extern "C" fn(*mut c_void) -> i32>,
            clock_data: Defaults,
        ) -> c_int;
        safe fn Pm_Read(stream: Borrowed<'_>, event: &mut Event, count: ReadCount) -> c_int;
        safe fn Pm_Close(stream: Stream) -> c_int;
    }

    struct Library {
        _guard: MutexGuard<'static, ()>,
    }

    impl Drop for Library {
        fn drop(&mut self) {
            Pm_Terminate();
        }
    }

    pub(in crate::input) struct PortMidi(Rc<Library>);
    pub(in crate::input) struct MidiInput {
        stream: Option<Stream>,
        _library: Rc<Library>,
    }

    impl PortMidi {
        pub(in crate::input) fn start() -> Result<Self, String> {
            static OWNER: Mutex<()> = Mutex::new(());
            let guard = OWNER.try_lock().map_err(|_| "PortMidi already running")?;
            // The desktop enumerates even after a driver initialization error.
            Pm_Initialize();
            Ok(Self(Rc::new(Library { _guard: guard })))
        }

        fn device(&self, id: i32) -> Device<'_> {
            Device(id, PhantomData)
        }

        pub(in crate::input) fn count(&self) -> i32 {
            Pm_CountDevices()
        }

        pub(in crate::input) fn info(&self, id: i32) -> PortInfo {
            let Some(info) = Pm_GetDeviceInfo(self.device(id)) else {
                return PortInfo::default();
            };
            PortInfo {
                valid: true,
                input: info.input != 0,
                opened: info.opened != 0,
                name: info.name.into(),
            }
        }

        pub(in crate::input) fn open_input(&mut self, id: i32) -> Option<MidiInput> {
            let mut stream = None;
            if Pm_OpenInput(
                &mut stream,
                self.device(id),
                DEFAULTS,
                Capacity::Events,
                Some(milliseconds),
                DEFAULTS,
            ) != 0
            {
                return None;
            }
            Some(MidiInput {
                stream: Some(stream?),
                _library: Rc::clone(&self.0),
            })
        }
    }

    impl MidiInput {
        pub(in crate::input) fn read(&mut self) -> MidiRead {
            let stream = self.stream.as_mut().expect("live MIDI stream");
            let mut event = Event::default();
            let count = Pm_Read(stream.borrow(), &mut event, ReadCount::One);
            MidiRead {
                count,
                message: event.message,
                timestamp: event.timestamp as u32,
            }
        }
    }

    impl Drop for MidiInput {
        fn drop(&mut self) {
            if let Some(stream) = self.stream.take() {
                Pm_Close(stream);
            }
        }
    }
}

#[cfg(performous_portmidi)]
pub(super) use midi::{MidiInput, PortMidi};
