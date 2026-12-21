#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use performous::cli::{DesktopBuild, desktop};

fn main() -> std::process::ExitCode {
    let (shared, locale) = match std::env::consts::OS {
        "windows" => (".", "locale"),
        "macos" => ("Contents/Resources", "Contents/Resources/Locale"),
        _ => ("share/games/performous", "share/locale"),
    };
    desktop(DesktopBuild {
        package: "Performous",
        version: env!("PERFORMOUS_VERSION"),
        shared,
        locale,
        midi: cfg!(performous_portmidi),
        webcam: cfg!(performous_avdevice),
    })
}
