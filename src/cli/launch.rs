use super::{
    audio_usage,
    ffi::{Argument, AudioProbe, Features, Options},
    parse, usage,
};
use crate::logging::{
    self,
    ffi::{Level, System},
};

use crate::{
    encoding::ffi::Codecs,
    game::Running,
    graph::AssetResult,
    settings::{Registry, ffi::LocaleHost},
};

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
pub(super) trait Driver {
    fn initialize(&self) -> i32;
    fn error_text(&self, code: i32) -> &str;
    fn terminate(&self);
}

struct AudioLibrary<D: Driver>(D);

impl<D: Driver> AudioLibrary<D> {
    fn open(driver: D) -> Result<Self, String> {
        let code = driver.initialize();
        if code != 0 {
            let error = driver.error_text(code);
            return Err(format!("Pa_Initialize failed: {error} ({code})\n"));
        }
        Ok(Self(driver))
    }
}

impl<D: Driver> Drop for AudioLibrary<D> {
    fn drop(&mut self) {
        self.0.terminate();
    }
}

// A live launch and a scripted launch share the same ordering and early
// exits. The concrete host selects its own platform and device bindings.
pub(super) trait Host {
    type Audio: Driver;

    fn print(&mut self, error: bool, bytes: &[u8]);
    fn codecs(&self) -> &Codecs;
    fn audio_driver(&mut self) -> Self::Audio;
    fn start_log(&mut self, console: Level, package: &str, version: &str) -> AssetResult<()>;
    fn features(&self) -> Features;
    fn configure(&mut self) -> AssetResult<()>;
    fn settings(&self) -> &Registry;
    fn audio_probe(&mut self) -> AssetResult<AudioProbe<'_>>;
    fn joystick(&mut self, title: &str) -> AssetResult<()>;
    fn catalog(&mut self) -> AssetResult<Option<cxx::UniquePtr<LocaleHost>>> {
        Ok(None)
    }
    fn open_game(&mut self, directory: &[u8], title: &str) -> AssetResult<Running>;
}

// Keep a failed game alive through its diagnostic. On normal teardown
// close the game before the host's log and terminate PortAudio last.
pub(super) struct Startup<H: Host> {
    game: Option<Running>,
    host: H,
    audio: Option<AudioLibrary<H::Audio>>,
}

impl<H: Host> Startup<H> {
    pub(super) fn new(host: H) -> Self {
        Self {
            game: None,
            host,
            audio: None,
        }
    }
}

fn initialize(
    startup: &mut Startup<impl Host>,
    level: &[u8],
    package: &str,
    version: &str,
) -> AssetResult<bool> {
    let app = &mut startup.host;
    let upper =
        crate::encoding::map_case(app.codecs(), level, crate::encoding::ffi::Mapping::Upper)?;
    let console = logging::level(&upper);
    match AudioLibrary::open(app.audio_driver()) {
        Ok(audio) => startup.audio = Some(audio),
        Err(message) => {
            app.print(true, message.as_bytes());
            return Ok(false);
        }
    }
    app.start_log(console, package, version)?;
    Ok(true)
}

pub(super) fn run(
    startup: &mut Startup<impl Host>,
    args: Vec<Argument>,
    package: &str,
    version: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let app = &mut startup.host;
    let options = parse(args);
    if !options.diagnostic.is_empty() {
        app.print(true, &options.diagnostic);
    }
    if let Some(exit) = early_exit(&options, package, version) {
        return Ok(match exit {
            Exit::Failure => false,
            Exit::Print(message) => {
                app.print(false, message.as_bytes());
                true
            }
        });
    }
    if !initialize(startup, &options.log.bytes, package, version)? {
        return Ok(false);
    }
    let app = &mut startup.host;
    let features = app.features();
    let report = feature_report(
        package,
        version,
        features.midi,
        features.webcam,
        features.server,
    );
    logging::record(System::LOGGER, Level::Notice, report.as_bytes());
    app.configure()?;
    if options.audiohelp {
        let message = b"Starting the audio subsystem for audiohelp (errors printed on console may be ignored).";
        logging::record(System::LOGGER, Level::Notice, message);
        // Keep the probed streams open until stdout has flushed.
        let probe = app.audio_probe()?;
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
    let title = format!("{package} {version}");
    if options.jstest {
        let message = concat!(
            "Starting jstest input test utility.\n",
            "Joystick utility - Touch your joystick to see buttons here\n",
            "Hit ESC (window focused) to quit",
        );
        logging::record(System::CONTROLLERS, Level::Info, message.as_bytes());
        if let Err(error) = super::joystick::run(app, &title) {
            logging::record(
                System::CONTROLLERS,
                Level::Error,
                format!("Caught error, exception={error}").as_bytes(),
            );
        }
    } else {
        logging::record(System::LOGGER, Level::Info, b"Loading assets...");
        let scripted = app.catalog()?;
        crate::settings::open_desktop_catalog(
            &mut app.settings().setting("game/language").edit(),
            scripted,
        )?;
        let game = app.open_game(&options.songlist.bytes, &title)?;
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
