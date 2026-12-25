use super::{
    audio_usage,
    desktop::{Desktop, DesktopBuild, desktop_probe},
    parse,
    types::{Argument, Options},
    usage,
};
use crate::logging::{self, Level, System};

use crate::graph::AssetResult;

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

pub(super) fn run(app: &mut Desktop, args: Vec<Argument>, build: &DesktopBuild) -> AssetResult<bool> {
    let package = build.package;
    let version = build.version;
    let options = parse(args);
    if !options.diagnostic.is_empty() {
        app.print(true, &options.diagnostic);
    }
    let diagnostic_version = format!("{version} (Rust)");
    if let Some(exit) = early_exit(&options, package, &diagnostic_version) {
        return Ok(match exit {
            Exit::Failure => false,
            Exit::Print(message) => {
                app.print(false, message.as_bytes());
                true
            }
        });
    }
    if !app.initialize(&options.log.bytes, build, &diagnostic_version)? {
        return Ok(false);
    }
    let report = feature_report(
        package,
        &diagnostic_version,
        build.midi,
        build.webcam,
        cfg!(feature = "webserver"),
    );
    logging::record(System::Logger, Level::Notice, report.as_bytes());
    crate::settings::load_desktop()?;
    let settings = crate::settings::desktop_settings();
    if options.audiohelp {
        let message = b"Starting the audio subsystem for audiohelp (errors printed on console may be ignored).";
        logging::record(System::Logger, Level::Notice, message);
        // Keep the probed streams open until stdout has flushed.
        let probe = desktop_probe();
        let _session = crate::devices::open_audio(probe.devices, probe.settings())?;
        let mut report = crate::devices::discover_report(probe.devices)?;
        report.push_str(audio_usage());
        app.print(false, report.as_bytes());
        return Ok(true);
    }
    for (name, list) in [("paths/songs", options.folders), ("audio/devices", options.devices)] {
        if !list.is_empty() {
            let binding = settings.setting(name);
            let mut item = binding.edit();
            let fields = item.list_mut()?;
            fields.clear();
            fields.extend(
                list.into_iter()
                    .map(|arg| crate::settings::types::Field { bytes: arg.bytes }),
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
        logging::record(System::Controllers, Level::Info, message.as_bytes());
        if let Err(error) = super::joystick::run(app, &title) {
            logging::record(
                System::Controllers,
                Level::Error,
                format!("Caught error, exception={error}").as_bytes(),
            );
        }
    } else {
        logging::record(System::Logger, Level::Info, b"Loading assets...");
        crate::settings::open_desktop_catalog(&mut settings.setting("game/language").edit())?;
        let game = crate::game::open_game(&options.songlist.bytes, &title, version, desktop_probe())?;
        app.game.insert(game).run(build.webcam)?;
        app.game = None;
    }
    logging::record(System::Logger, Level::Info, b"Exiting normally.");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::argument;

    #[test]
    fn early_exits_do_not_create_audio_or_load_configuration() {
        for (args, expected) in [
            (vec!["--help", "--version", "--jstest"], Exit::Print("Game v\n".into())),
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
