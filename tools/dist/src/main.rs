//! Stage a Cargo release with its data files, translations and desktop integration.
#![forbid(unsafe_code)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(any(windows, target_os = "linux"))]
mod windows;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(command: &mut Command) -> Result {
    let status = command.status().map_err(|e| {
        format!(
            "Cannot run {}: {e}",
            command.get_program().to_string_lossy()
        )
    })?;
    if !status.success() {
        return Err(format!("Command failed: {command:?}").into());
    }
    Ok(())
}

fn copy(src: impl AsRef<Path>, dest: &Path) -> Result {
    let src = src.as_ref();
    if src.is_dir() {
        fs::create_dir_all(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy(entry.path(), &dest.join(entry.file_name()))?;
        }
    } else {
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::copy(src, dest).map_err(|e| format!("{} to {}: {e}", src.display(), dest.display()))?;
    }
    Ok(())
}

fn install_data(data: &Path, locales: &Path, msgfmt: impl Fn() -> Command) -> Result {
    for name in [
        "config",
        "backgrounds",
        "fonts",
        "shaders",
        "sounds",
        "themes",
        "xsl",
    ] {
        copy(Path::new("data").join(name), &data.join(name))?;
    }
    copy("LICENSE.md", &data.join("LICENSE.md"))?;
    copy("docs/license", &data.join("license"))?;
    copy("docs/Authors.txt", &data.join("Authors.txt"))?;
    for entry in fs::read_dir("lang")? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "po") {
            let dir = locales.join(path.file_stem().unwrap()).join("LC_MESSAGES");
            fs::create_dir_all(&dir)?;
            run(msgfmt().arg("-o").arg(dir.join("Performous.mo")).arg(path))?;
        }
    }
    Ok(())
}

fn build(cargo: &mut Command) -> Result<PathBuf> {
    use serde_json::Value;
    let output = cargo
        .arg("--message-format=json-render-diagnostics")
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err("Cargo release build failed".into());
    }
    // Cargo resolves custom target directories and cross-compilation paths.
    for line in output
        .stdout
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
    {
        let item: Value = serde_json::from_slice(line)?;
        if item["target"]["name"] == "performous"
            && let Some(path) = item["executable"].as_str()
        {
            return Ok(path.into());
        }
    }
    Err("Missing Performous binary in Cargo build output".into())
}

fn main() -> Result {
    let mut args = env::args_os().skip(1);
    let system = args.next().unwrap_or_else(|| env::consts::OS.into());
    let dir = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new("target/dist").join(&system));
    let system = system.to_str().ok_or("Expected a platform name")?;
    if args.next().is_some()
        || !matches!(system, "windows" | "macos" | "linux")
        || (system != env::consts::OS && !(cfg!(target_os = "linux") && system == "windows"))
    {
        return Err(
            "Usage: cargo dist [linux|windows|macos] [destination] or cargo dist windows --setup"
                .into(),
        );
    }
    #[cfg(any(windows, target_os = "linux"))]
    if system == "windows" && dir == Path::new("--setup") {
        println!(
            "Windows build tools ready in {}",
            windows::setup()?.display()
        );
        return Ok(());
    }
    let dir = std::path::absolute(dir)?;
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["build", "--locked", "--release", "--bin", "performous"]);
    let msgfmt = || Command::new("msgfmt");
    match system {
        #[cfg(any(windows, target_os = "linux"))]
        "windows" => windows::package(&mut cargo, &dir)?,
        "macos" => {
            let app = dir.join("Performous.app/Contents");
            let resources = app.join("Resources");
            copy(build(&mut cargo)?, &app.join("MacOS/Performous"))?;
            install_data(&resources, &resources.join("Locale"), msgfmt)?;
            copy(
                "osx-utils/resources/performous.icns",
                &resources.join("performous.icns"),
            )?;
            let metadata: serde_json::Value = serde_json::from_slice(
                &Command::new(env!("CARGO"))
                    .args(["metadata", "--no-deps", "--format-version=1"])
                    .output()?
                    .stdout,
            )?;
            let version = metadata["packages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|item| item["name"] == "performous")
                .and_then(|item| item["version"].as_str())
                .ok_or("Missing package version")?;
            let plist = include_str!("../../../osx-utils/resources/Info.plist.in")
                .replace("@MACOSX_BUNDLE_SHORT_VERSION_STRING@", version)
                .replace("@MACOSX_BUNDLE_BUNDLE_VERSION@", version)
                .replace(
                    "__PERFORMOUS_MIN_OS_VERSION__",
                    &env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "15.0".into()),
                )
                .replace("@MACOSX_BUNDLE_COPYRIGHT@", "The Performous Team");
            fs::write(app.join("Info.plist"), plist)?;
            run(Command::new("python3")
                .arg("osx-utils/macos-bundler.py")
                .arg(&dir))?;
        }
        _ => {
            copy(build(&mut cargo)?, &dir.join("bin/performous"))?;
            install_data(
                &dir.join("share/games/performous"),
                &dir.join("share/locale"),
                msgfmt,
            )?;
            copy(
                "data/performous.desktop",
                &dir.join("share/applications/performous.desktop"),
            )?;
            copy(
                "data/themes/default/icon.svg",
                &dir.join("share/icons/hicolor/scalable/apps/performous.svg"),
            )?;
        }
    }
    println!("Installed Performous in {}", dir.display());
    Ok(())
}
