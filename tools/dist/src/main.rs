//! Stage a Cargo release with its data files, translations and desktop integration.
#![forbid(unsafe_code)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

mod macos;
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

struct Build {
    executable: PathBuf,
    version: String,
}

impl Build {
    fn release_version(&self) -> Result<&str> {
        // This is also substituted into an NSIS script.
        if self.version.is_empty()
            || !self
                .version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-_+".contains(c))
        {
            return Err(format!("Invalid release filename version {:?}", self.version).into());
        }
        Ok(&self.version)
    }
}

fn build(cargo: &mut Command) -> Result<Build> {
    use serde_json::Value;
    let output = cargo
        .arg("--message-format=json-render-diagnostics")
        .stderr(std::process::Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err("Cargo release build failed".into());
    }
    // Cargo resolves custom target directories and cross-compilation paths.
    // Use the same version as the executable, including Git and release overrides.
    let mut version = None;
    let mut executable = None;
    for line in output
        .stdout
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
    {
        let item: Value = serde_json::from_slice(line)?;
        if item["target"]["name"] == "performous"
            && let Some(path) = item["executable"].as_str()
        {
            executable = Some(path.into());
        }
        if item["reason"] == "build-script-executed"
            && let Some(vars) = item["env"].as_array()
            && let Some(pair) = vars.iter().find(|pair| pair[0] == "PERFORMOUS_VERSION")
        {
            version = pair[1].as_str().map(str::to_owned);
        }
    }
    Ok(Build {
        executable: executable.ok_or("Missing Performous binary in Cargo build output")?,
        version: version.ok_or("Missing Performous version in Cargo build output")?,
    })
}

fn main() -> Result {
    let mut args = env::args_os().skip(1);
    let system = args.next().unwrap_or_else(|| env::consts::OS.into());
    let system = system.to_str().ok_or("Expected a platform name")?;
    let mut dir = None;
    let mut extra = None;
    for arg in args {
        if arg.to_string_lossy().starts_with("--") {
            if extra.replace(arg).is_some() {
                return Err("Expected one packaging option".into());
            }
        } else if dir.replace(PathBuf::from(arg)).is_some() {
            return Err("Expected one destination directory".into());
        }
    }
    let option = extra.as_deref().map(|s| s.to_str().unwrap_or_default());
    if !matches!(
        (system, option),
        ("windows", None | Some("--installer" | "--setup"))
            | ("macos", None | Some("--dmg"))
            | ("linux", None)
    ) || (option == Some("--setup") && dir.is_some())
        || (system != env::consts::OS && !(cfg!(target_os = "linux") && system == "windows"))
    {
        return Err("Usage: cargo dist [linux|windows|macos] [destination] [--installer (Windows) | --dmg (macOS)] or cargo dist windows --setup".into());
    }
    #[cfg(any(windows, target_os = "linux"))]
    if option == Some("--setup") {
        println!(
            "Windows build tools ready in {}",
            windows::setup()?.display()
        );
        return Ok(());
    }
    let dir = dir.unwrap_or_else(|| Path::new("target/dist").join(system));
    let dir = std::path::absolute(dir)?;
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["build", "--locked", "--release", "--bin", "performous"]);
    let msgfmt = || Command::new("msgfmt");
    match system {
        #[cfg(any(windows, target_os = "linux"))]
        "windows" => windows::package(&mut cargo, &dir, option == Some("--installer"))?,
        "macos" => macos::package(&mut cargo, &dir, option == Some("--dmg"))?,
        _ => {
            copy(build(&mut cargo)?.executable, &dir.join("bin/performous"))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_versions_allow_build_metadata_but_no_path_or_script_syntax() {
        let mut game = Build {
            executable: PathBuf::from("performous"),
            version: "1.3.1+git-a1b2-PR42-alpha".into(),
        };
        assert_eq!(game.release_version().unwrap(), game.version);
        for bad in ["", "../other", "x\\y", "x\"\n!include", "$INSTDIR"] {
            game.version = bad.into();
            assert!(game.release_version().is_err(), "{bad:?}");
        }
    }
}
