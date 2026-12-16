use super::{
    audio_usage,
    ffi::{Application, Argument, AudioDriver, Options},
    parse, usage,
};
use crate::logging::{
    self,
    ffi::{Level, System},
};

#[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
use super::ffi::Resource;
use std::pin::Pin;

#[derive(Debug, PartialEq, Eq)]
enum Exit {
    Failure,
    Print(String),
}

fn early_exit(options: &Options, package: &str, version: &str) -> Option<Exit> {
    if options.failed {
        Some(Exit::Failure)
    } else if options.version {
        Some(Exit::Print(format!("{package} {version}\n")))
    } else if options.help {
        Some(Exit::Print(usage().to_owned()))
    } else {
        None
    }
}

fn feature_report(package: &str, version: &str, midi: bool, webcam: bool, server: bool) -> String {
    let state = |flag| if flag { "Enabled" } else { "Disabled" };
    format!(
        "{package} {version} starting...\n\
        {0}Internationalization:     Enabled.\n\
        {0}MIDI Hardware I/O:        {1}.\n\
        {0}Webcam support:           {2}.\n\
        {0}Webserver support:        {3}.\n",
        "             └---",
        state(midi),
        state(webcam),
        state(server)
    )
}

// PortAudio requires one termination per successful initialization.
// Keep the library alive until every stream and the log have closed.
struct AudioLibrary(cxx::UniquePtr<AudioDriver>);

impl AudioLibrary {
    fn open(driver: cxx::UniquePtr<AudioDriver>) -> Result<Self, String> {
        let code = driver.initialize();
        if code != 0 {
            let error = driver.error_text(code);
            return Err(format!("Pa_Initialize failed: {error} ({code})\n"));
        }
        Ok(Self(driver))
    }
}

impl Drop for AudioLibrary {
    fn drop(&mut self) {
        self.0.terminate();
    }
}

// Fields drop in order. Teardown runs after the game, including its
// last saved settings and the final diagnostic, and before the console.
pub(super) struct Startup {
    // A fatal startup error must reach the reporter with the game alive.
    // In particular, do not save a partially loaded database on that path.
    game: Option<crate::game::Running>,
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    platform: cxx::UniquePtr<Resource>,
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    scripted_logger: cxx::UniquePtr<Resource>,
    logger: Option<logging::DesktopLog>,
    audio: Option<AudioLibrary>,
    // The standalone desktop discovers its files from the build directories.
    // Embedded hosts prepare their own registry at the same point.
    directories: Option<Directories>,
}

impl Default for Startup {
    fn default() -> Self {
        Self {
            game: None,
            #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
            platform: cxx::UniquePtr::null(),
            #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
            scripted_logger: cxx::UniquePtr::null(),
            logger: None,
            audio: None,
            directories: None,
        }
    }
}

impl Startup {
    fn open_game(
        &self,
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))] app: Pin<
            &mut Application,
        >,
        directory: &[u8],
    ) -> crate::graph::AssetResult<crate::game::Running> {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        if self.directories.is_none() {
            return Ok(crate::game::Running::Scripted(app.scripted_game(directory)));
        }
        #[cfg(feature = "desktop-sdl")]
        return crate::game::open_game(directory).map(crate::game::Running::Live);
        #[cfg(not(feature = "desktop-sdl"))]
        Err("Desktop startup requires SDL".into())
    }
}

struct Directories {
    shared: String,
    locale: String,
}

#[cfg(performous_desktop)]
impl Startup {
    pub(super) fn desktop(shared: String, locale: String) -> Self {
        Self {
            directories: Some(Directories { shared, locale }),
            ..Self::default()
        }
    }
}

// Windows has already attached its console before parsing the arguments.
// PortAudio must precede configuration, and a failure still goes to stderr
// before the log redirect or any file initialization.
fn initialize(
    startup: &mut Startup,
    mut app: Pin<&mut Application>,
    level: &[u8],
    package: &str,
    version: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let upper =
        crate::encoding::map_case(app.codecs(), level, crate::encoding::ffi::Mapping::Upper)?;
    let console = logging::level(&upper);
    match AudioLibrary::open(app.as_mut().audio_driver()) {
        Ok(audio) => startup.audio = Some(audio),
        Err(message) => {
            app.print(true, message.as_bytes());
            return Ok(false);
        }
    }
    if let Some(paths) = &startup.directories {
        #[cfg(all(performous_desktop, windows))]
        let roaming = super::desktop::roaming_folder()?;
        #[cfg(not(all(performous_desktop, windows)))]
        let roaming = "";
        crate::assets::bootstrap(&paths.shared, &paths.locale, roaming.as_bytes())?;
        startup.logger = Some(logging::start_desktop(package, version, console)?);
    } else {
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        {
            app.as_mut().scripted_paths()?;
            startup.scripted_logger = app.as_mut().start_logging(console);
            startup.platform = app.scripted_platform();
        }
    }
    // macOS resolves the bundle after the logger has claimed stderr.
    #[cfg(all(performous_desktop, target_os = "macos"))]
    if startup.directories.is_some() {
        super::desktop::configure_bundle()?;
    }
    Ok(true)
}

pub(super) fn launch(
    app: Pin<&mut Application>,
    args: Vec<Argument>,
    package: &str,
    version: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    run(&mut Startup::default(), app, args, package, version)
}

pub(super) fn run(
    startup: &mut Startup,
    mut app: Pin<&mut Application>,
    args: Vec<Argument>,
    package: &str,
    version: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let options = parse(args);
    if !options.diagnostic.is_empty() {
        app.as_mut().print(true, &options.diagnostic);
    }
    if let Some(exit) = early_exit(&options, package, version) {
        return Ok(match exit {
            Exit::Failure => false,
            Exit::Print(message) => {
                app.as_mut().print(false, message.as_bytes());
                true
            }
        });
    }
    if !initialize(startup, app.as_mut(), &options.log.bytes, package, version)? {
        return Ok(false);
    }
    let features = app.features();
    let report = feature_report(
        package,
        version,
        features.midi,
        features.webcam,
        features.server,
    );
    logging::record(System::LOGGER, Level::Notice, report.as_bytes());
    if startup.directories.is_some() {
        crate::settings::load_desktop(app.codecs())?;
    } else {
        app.as_mut().configure_embedded()?;
    }
    if options.audiohelp {
        let message = b"Starting the audio subsystem for audiohelp (errors printed on console may be ignored).";
        logging::record(System::LOGGER, Level::Notice, message);
        // Keep the probed streams open until stdout has flushed.
        let probe = app.as_mut().audio_probe();
        let _session = crate::devices::open_audio(probe.devices, probe.labels, probe.settings())?;
        let mut report = crate::devices::discover_report(probe.devices)?;
        report.push_str(audio_usage());
        app.print(false, report.as_bytes());
        return Ok(true);
    }
    for (name, list) in [
        ("paths/songs", options.folders),
        ("audio/devices", options.devices),
    ] {
        if !list.is_empty() {
            let binding = app.settings().setting(name);
            let mut item = binding.edit();
            item.check_list()?;
            let fields = &mut item.value.text;
            fields.clear();
            fields.extend(
                list.into_iter()
                    .map(|arg| crate::settings::ffi::Field { bytes: arg.bytes }),
            );
        }
    }
    if options.jstest {
        let message = concat!(
            "Starting jstest input test utility.\n",
            "Joystick utility - Touch your joystick to see buttons here\n",
            "Hit ESC (window focused) to quit",
        );
        logging::record(System::CONTROLLERS, Level::Info, message.as_bytes());
        if let Err(error) = super::joystick::run(app) {
            logging::record(
                System::CONTROLLERS,
                Level::Error,
                format!("Caught error, exception={error}").as_bytes(),
            );
        }
    } else {
        logging::record(System::LOGGER, Level::Info, b"Loading assets...");
        #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
        let scripted = if startup.directories.is_none() {
            Some(app.as_mut().scripted_catalog()?)
        } else {
            None
        };
        #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
        let scripted = None;
        crate::settings::open_desktop_catalog(
            &mut app.settings().setting("game/language").edit(),
            scripted,
        )?;
        let game = startup.open_game(
            #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
            app,
            &options.songlist.bytes,
        )?;
        startup.game.insert(game).run(features.webcam)?;
        startup.game = None;
    }
    logging::record(System::LOGGER, Level::Info, b"Exiting normally.");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::argument;

    #[test]
    fn early_exits_do_not_create_audio_or_load_configuration() {
        for (args, expected) in [
            (
                vec!["--help", "--version", "--jstest"],
                Exit::Print("Game v\n".into()),
            ),
            (vec!["--help", "--audiohelp"], Exit::Print(usage().into())),
            (vec!["--audio", "-v"], Exit::Failure),
        ] {
            let options = parse(args.iter().map(|arg| argument(arg.as_bytes())).collect());
            assert_eq!(early_exit(&options, "Game", "v"), Some(expected));
        }
    }

    #[test]
    fn optional_features_keep_the_startup_log_alignment() {
        assert_eq!(
            feature_report("Performous", "1.3.1", true, false, true),
            "Performous 1.3.1 starting...\n             └---Internationalization:     Enabled.\n             └---MIDI Hardware I/O:        Enabled.\n             └---Webcam support:           Disabled.\n             └---Webserver support:        Enabled.\n"
        );
    }
}
