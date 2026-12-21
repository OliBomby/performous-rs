//! Desktop command line. Preserve Boost.Program_options short groups, unique
//! long prefixes, composing device and path lists, and diagnostic precedence.
use ffi::{Argument, Options};
#[cfg(performous_desktop)]
mod desktop;
#[cfg(any(test, performous_desktop))]
fn panic_message(payload: &(dyn std::any::Any + Send)) -> Vec<u8> {
    if let Some(message) = payload.downcast_ref::<String>() {
        message.as_bytes().to_vec()
    } else if let Some(message) = payload.downcast_ref::<&str>() {
        message.as_bytes().to_vec()
    } else {
        b"Unknown exception (not derived from std::exception).".to_vec()
    }
}
#[cfg(all(performous_desktop, feature = "native-tests"))]
mod exception;
#[cfg(performous_desktop)]
pub use desktop::{DesktopBuild, desktop};
mod joystick;
pub(crate) use joystick::Diagnostic;
mod launch;
#[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
mod scripted;
#[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
use scripted::launch;

#[allow(unsafe_code)]
#[cfg_attr(not(performous_bridge), performous_shared_types::data)]
#[cxx::bridge(namespace = "cli")]
mod native {
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Argument {
        bytes: Vec<u8>,
    }
    extern "C++" {
        include!("performous-core/src/devices.rs.h");
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
        include!("performous-core/src/logging.rs.h");
        #[namespace = "logging"]
        type Level = crate::logging::ffi::Level;
        include!("performous-core/src/settings/locale.rs.h");
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        #[namespace = "settings"]
        type LocaleHost = crate::settings::ffi::LocaleHost;
    }
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    struct AudioProbe<'a> {
        devices: &'a Discovery,
        labels: &'a Labels,
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        config: &'a Registry,
    }
    struct Features {
        midi: bool,
        webcam: bool,
        server: bool,
    }

    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    // SAFETY: the application remains pinned for the synchronous launch.
    // Platform calls consume the argument views before returning and never
    // propagate C++ exceptions through Rust. Audio error strings are
    // static PortAudio messages or literals owned by the test driver.
    unsafe extern "C++" {
        include!("application.hh");
        type Application;
        type Resource;
        fn print(self: Pin<&mut Application>, error: bool, bytes: &[u8]);
        type AudioDriver;
        fn audio_driver(self: Pin<&mut Application>) -> UniquePtr<AudioDriver>;
        fn initialize(self: &AudioDriver) -> i32;
        fn error_text(self: &AudioDriver, code: i32) -> &str;
        fn terminate(self: &AudioDriver);
        fn scripted_paths(self: Pin<&mut Application>) -> Result<()>;
        fn start_logging(self: Pin<&mut Application>, level: Level) -> UniquePtr<Resource>;
        fn scripted_platform(self: Pin<&mut Application>) -> UniquePtr<Resource>;
        fn features(self: &Application) -> Features;
        fn configure_embedded(self: Pin<&mut Application>) -> Result<()>;
        fn scripted_catalog(self: Pin<&mut Application>) -> Result<UniquePtr<LocaleHost>>;
        fn audio_probe(self: Pin<&mut Application>) -> AudioProbe<'_>;
        fn settings(self: &Application) -> &Registry;
        type TestWindow;
        fn scripted_start(self: Pin<&mut TestWindow>) -> Result<()>;
        fn joystick_test(self: Pin<&mut Application>) -> Result<UniquePtr<TestWindow>>;
        #[namespace = "desktop"]
        type EventSource = crate::game::EventSource;
        fn events(self: Pin<&mut TestWindow>) -> &mut EventSource;
        fn blank(self: Pin<&mut TestWindow>) -> Result<()>;
        fn swap(self: Pin<&mut TestWindow>) -> Result<()>;
        #[namespace = "desktop"]
        type FrameHost = crate::game::ffi::FrameHost;
        fn scripted_game(self: Pin<&mut Application>, songlist: &[u8]) -> UniquePtr<FrameHost>;
    }

    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    extern "Rust" {
        fn launch(
            app: Pin<&mut Application>,
            args: Vec<Argument>,
            package: &str,
            version: &str,
        ) -> Result<bool>;
        fn argument(value: &[u8]) -> Argument;
    }
}

pub mod ffi {
    pub use super::native::*;
    #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
    pub struct AudioProbe<'a> {
        pub devices: &'a crate::devices::ffi::Discovery,
        pub labels: &'a crate::settings::ffi::Labels,
    }
    #[derive(Debug, Default)]
    pub struct Options {
        pub help: bool,
        pub version: bool,
        pub audiohelp: bool,
        pub jstest: bool,
        pub failed: bool,
        pub diagnostic: Vec<u8>,
        pub log: Argument,
        pub songlist: Argument,
        pub devices: Vec<Argument>,
        pub folders: Vec<Argument>,
    }
    #[derive(Debug, Default)]
    pub struct JoystickTest {
        pub previous: bool,
        pub device: i32,
        pub axis: u8,
        pub value: i16,
    }
}

impl<'a> ffi::AudioProbe<'a> {
    pub(crate) fn settings(&self) -> &'a crate::settings::Registry {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        return self.config;
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        crate::settings::desktop_settings()
    }
}

// SDL passes UTF-8 paths on Windows. Unix paths can contain arbitrary
// nonzero bytes, so converting through a String would lose filenames.
#[cfg(any(feature = "desktop-sdl", test))]
fn native_argument(value: std::ffi::OsString) -> Argument {
    #[cfg(windows)]
    let bytes = value.to_string_lossy().as_bytes().to_vec();
    #[cfg(not(windows))]
    let bytes = value.into_encoded_bytes();
    Argument { bytes }
}

#[test]
fn native_arguments_preserve_spaces_unicode_and_empty_values() {
    for s in ["", "Song folder/夏", "--songlist=Zoë"] {
        assert_eq!(native_argument(s.into()).bytes, s.as_bytes());
    }
}

#[cfg(unix)]
#[test]
fn native_arguments_preserve_non_utf8_folder_names() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let bytes = b"songs/\xff";
    assert_eq!(
        native_argument(OsString::from_vec(bytes.to_vec())).bytes,
        bytes
    );
}

pub fn argument(value: &[u8]) -> Argument {
    Argument {
        bytes: value.to_vec(),
    }
}

pub fn usage() -> &'static str {
    concat!(
        "\n",
        "Generic options:\n",
        "  -h [ --help ]          Print this message.\n",
        "  -? [ --? ]             Print this message.\n",
        "  -l [ --log ] <level>   Minimum level to log to console. Possible values are: trace, debug, info, notice, warn, error and off. Default is 'notice'. Unless \n",
        "                         'trace' is specified, the logfile will always be set to 'debug'.\n",
        "  -v [ --version ]       Display version number\n",
        "  --songlist <path>      Save a list of songs in the specified folder\n",
        "\n",
        "Configuration options:\n",
        "  --audio <device>       Specify a string to match audio devices to use; see audiohelp for details.\n",
        "  --audiohelp            Print audio related information\n",
        "  --jstest               Utility to get joystick button mappings\n",
        "\n",
        "  Any arguments without a switch are interpreted as song folders.\n",
        "\n",
    )
}

pub fn audio_usage() -> &'static str {
    concat!(
        "Example --audio parameters\n",
        "  --audio \"out=2\"         # Pick first working two-channel playback device\n",
        "  --audio \"dev=1 out=2\"   # Pick device id 1 and assign stereo playback\n",
        "  --audio 'dev=\"HDA Intel\" mics=blue,red'   # HDA Intel with two mics\n",
        "  --audio 'dev=pulse out=2 mics=blue'       # PulseAudio with input and output\n",
    )
}

const NAMES: [&str; 9] = [
    "?",
    "audio",
    "audiohelp",
    "help",
    "jstest",
    "log",
    "songdir",
    "songlist",
    "version",
];

enum Issue {
    Unknown(Vec<u8>),
    Invalid(String),
}

fn long_name(name: &[u8], original: &[u8]) -> Result<&'static str, Issue> {
    let mut matches = NAMES.into_iter().filter(|n| n.as_bytes().starts_with(name));
    let first = matches
        .next()
        .ok_or_else(|| Issue::Unknown(original.to_vec()))?;
    if first.as_bytes() != name
        && let Some(second) = matches.next()
    {
        return Err(Issue::Invalid(format!(
            "option '{}' is ambiguous and matches '--{first}', and '--{second}'",
            String::from_utf8_lossy(original)
        )));
    }
    Ok(first)
}

fn missing_after_equals(name: &str) -> Issue {
    let label = if name.is_empty() {
        String::new()
    } else {
        format!(" '--{name}'")
    };
    Issue::Invalid(format!(
        "the argument for option{label} should follow immediately after the equal sign"
    ))
}

#[derive(Default)]
struct Parser {
    options: Options,
    seen: Vec<&'static str>,
    duplicate: Option<&'static str>,
}

impl Parser {
    fn option(
        &mut self,
        name: &'static str,
        attached: Option<&[u8]>,
        rest: &mut impl Iterator<Item = Argument>,
    ) -> Result<(), Issue> {
        if !matches!(name, "audio" | "songdir") {
            if self.seen.contains(&name) {
                self.duplicate.get_or_insert(name);
            } else {
                self.seen.push(name);
            }
        }
        let mut value = || {
            if let Some(value) = attached {
                return Ok(argument(value));
            }
            // Only a standalone, recognized short option prevents consuming
            // the next token as a value, even if it starts with two dashes.
            let missing = || {
                Issue::Invalid(format!(
                    "the required argument for option '--{name}' is missing"
                ))
            };
            let value = rest.next().ok_or_else(missing)?;
            match value.bytes.as_slice() {
                b"-h" | b"-?" | b"-l" | b"-v" => Err(missing()),
                v if v.starts_with(b"--")
                    && v.iter().position(|&b| b == b'=') == Some(v.len() - 1) =>
                {
                    Err(missing_after_equals(name))
                }
                _ => Ok(value),
            }
        };
        match name {
            "log" => self.options.log = value()?,
            "songlist" => self.options.songlist = value()?,
            "audio" => self.options.devices.push(value()?),
            "songdir" => self.options.folders.push(value()?),
            _ if attached.is_some() => {
                return Err(Issue::Invalid(format!(
                    "option '--{name}' does not take any arguments"
                )));
            }
            "help" | "?" => self.options.help = true,
            "version" => self.options.version = true,
            "jstest" => self.options.jstest = true,
            "audiohelp" => self.options.audiohelp = true,
            _ => return Err(Issue::Unknown(name.as_bytes().to_vec())),
        }
        Ok(())
    }

    fn read(mut self, args: Vec<Argument>) -> Result<Options, Issue> {
        let mut rest = args.into_iter();
        while let Some(arg) = rest.next() {
            let bytes = arg.bytes.as_slice();
            if bytes == b"--" {
                self.options.folders.extend(rest);
                break;
            }
            if let Some(long) = bytes.strip_prefix(b"--") {
                let (name, attached) = if let Some(eq) = long.iter().position(|&b| b == b'=') {
                    if eq + 1 == long.len() {
                        return Err(missing_after_equals(&String::from_utf8_lossy(&long[..eq])));
                    }
                    (&long[..eq], Some(&long[eq + 1..]))
                } else {
                    (long, None)
                };
                let name = if name.is_empty() {
                    "songdir"
                } else {
                    long_name(name, bytes)?
                };
                self.option(name, attached, &mut rest)?;
            } else if bytes.starts_with(b"-") && bytes.len() > 1 {
                for (i, &flag) in bytes.iter().enumerate().skip(1) {
                    let name = match flag {
                        b'h' => "help",
                        b'?' => "?",
                        b'v' => "version",
                        b'l' => "log",
                        _ => return Err(Issue::Unknown(arg.bytes)),
                    };
                    let suffix = &bytes[i + 1..];
                    if name == "log" {
                        self.option(name, (!suffix.is_empty()).then_some(suffix), &mut rest)?;
                        break;
                    }
                    self.option(name, None, &mut rest)?;
                }
            } else {
                self.options.folders.push(arg);
            }
        }
        // Boost checks duplicates when storing the parsed options, after
        // all tokenization and missing-value diagnostics have succeeded.
        if let Some(name) = self.duplicate {
            return Err(Issue::Invalid(format!(
                "option '--{name}' cannot be specified more than once"
            )));
        }
        Ok(self.options)
    }
}

pub fn parse(args: Vec<Argument>) -> Options {
    match Parser::default().read(args) {
        Ok(options) => options,
        Err(Issue::Unknown(token)) => Options {
            help: true,
            diagnostic: [b"unrecognised option '".as_slice(), &token, b"'\n\n"].concat(),
            ..Default::default()
        },
        Err(Issue::Invalid(message)) => Options {
            failed: true,
            diagnostic: format!("Error parsing program options. Exception={message}\n")
                .into_bytes(),
            ..Default::default()
        },
    }
}

pub fn keycode(code: i32, name: &str, mods: u16) -> String {
    let name = if name.is_empty() { "UNKNOWN" } else { name };
    let mut keys = String::new();
    // Left and right modifiers collapse to a single SDL modifier name.
    for (mask, label) in [
        (0xc0, "CTRL"),
        (0x03, "SHIFT"),
        (0x0300, "ALT"),
        (0x0c00, "GUI"),
    ] {
        if mods & mask != 0 {
            if !keys.is_empty() {
                keys.push('+');
            }
            keys.push_str(label);
        }
    }
    if keys.is_empty() {
        keys.push_str("NONE");
    }
    format!("Keyboard key={code}({name}), modifier={keys}.")
}

pub fn button(device: i32, button: u8, state: u8) -> String {
    format!("Joy ID={device}, button={button}, state={state}.")
}

pub fn hat(device: i32, hat: u8, value: u8) -> String {
    format!("Joy ID={device}, hat={hat}, value={value}.")
}

impl ffi::JoystickTest {
    pub fn motion(&mut self, device: i32, axis: u8, value: i16) -> String {
        if self.previous && (self.device, self.axis, self.value) == (device, axis, value) {
            return String::new();
        }
        *self = Self {
            previous: true,
            device,
            axis,
            value,
        };
        format!("Joy ID={device}, axis={axis}, value={value}.")
    }
}

#[test]
fn panic_payload_preserves_borrowed_and_owned_diagnostics() {
    assert_eq!(panic_message(&"opening 曲"), "opening 曲".as_bytes());
    assert_eq!(
        panic_message(&String::from("mixer stopped")),
        b"mixer stopped"
    );
    assert_eq!(
        panic_message(&42),
        b"Unknown exception (not derived from std::exception)."
    );
}
