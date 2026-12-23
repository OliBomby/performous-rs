//! Desktop command line. Preserve Boost.Program_options short groups, unique
//! long prefixes, composing device and path lists, and diagnostic precedence.
use types::{Argument, Options};

mod desktop;

// The desktop hook runs before catch_unwind. Suppress its fatal dialog only
// on the thread running a disposable task, never for the whole application.
thread_local! {
    static IN_TASK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn catch_task<T>(
    task: impl FnOnce() -> T + std::panic::UnwindSafe,
) -> Result<T, String> {
    let previous = IN_TASK.replace(true);
    let result = std::panic::catch_unwind(task);
    IN_TASK.set(previous);
    result.map_err(|payload| String::from_utf8_lossy(&panic_message(&*payload)).into_owned())
}

#[test]
fn task_panic_handling_is_nested_and_thread_local() {
    catch_task(|| {
        assert!(IN_TASK.get());
        assert!(!std::thread::spawn(|| IN_TASK.get()).join().unwrap());
        assert_eq!(catch_task(|| panic!("bad input")).unwrap_err(), "bad input");
        assert!(IN_TASK.get());
    })
    .unwrap();
    assert!(!IN_TASK.get());
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> Vec<u8> {
    if let Some(message) = payload.downcast_ref::<String>() {
        message.as_bytes().to_vec()
    } else if let Some(message) = payload.downcast_ref::<&str>() {
        message.as_bytes().to_vec()
    } else {
        b"Unknown exception (not derived from std::exception).".to_vec()
    }
}

pub use desktop::{DesktopBuild, desktop};
mod joystick;
pub(crate) use joystick::Diagnostic;
mod launch;

pub mod types {
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Argument {
        pub bytes: Vec<u8>,
    }

    pub struct Features {
        pub midi: bool,
        pub webcam: bool,
        pub server: bool,
    }

    pub struct AudioProbe<'a> {
        pub devices: &'a crate::devices::types::Discovery,
        pub labels: &'a crate::settings::types::Labels,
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

impl<'a> types::AudioProbe<'a> {
    pub(crate) fn settings(&self) -> &'a crate::settings::Registry {
        crate::settings::desktop_settings()
    }
}

// SDL passes UTF-8 paths on Windows. Unix paths can contain arbitrary
// nonzero bytes, so converting through a String would lose filenames.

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

pub(crate) fn usage() -> &'static str {
    concat!(
        "Usage: performous [options] [song-folder ...]\n",
        "\n",
        "Generic options:\n",
        "  -h, --help             Show this help and exit. Also accepts -? and --?.\n",
        "  -v, --version          Show the version and exit.\n",
        "  -l, --log <level>      Set the console log level to trace, debug, info,\n",
        "                         notice (default), warning, error or off. The log\n",
        "                         file uses debug unless you select trace.\n",
        "  --songlist <folder>    Write songlist.xml in the specified folder.\n",
        "\n",
        "Configuration options:\n",
        "  --songdir <folder>     Scan this folder for songs. Repeat for more folders\n",
        "                         or pass folder paths without a flag. These paths\n",
        "                         replace the configured user song folders.\n",
        "  --audio <device>       Set an audio device rule. Repeat for more devices.\n",
        "  --audiohelp            List audio devices and show example rules, then exit.\n",
        "  --jstest               Show joystick button mappings. Press Esc to exit.\n",
        "\n",
    )
}

pub(crate) fn audio_usage() -> &'static str {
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

impl types::JoystickTest {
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
