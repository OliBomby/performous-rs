mod installer;
mod sdk;

use super::{Result, build, copy, install_data, run};
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const TARGET: &str = "x86_64-pc-windows-gnu";

pub(super) fn setup() -> Result<PathBuf> {
    if !cfg!(target_arch = "x86_64") {
        return Err("The Windows SDK requires an x86-64 host".into());
    }
    let output = Command::new("rustc")
        .args(["--print", "target-libdir", "--target", TARGET])
        .output()?;
    if !output.status.success() || !Path::new(std::str::from_utf8(&output.stdout)?.trim()).is_dir()
    {
        run(Command::new("rustup").args(["target", "add", TARGET]))
            .map_err(|e| format!("Install the Rust target {TARGET}: {e}"))?;
    }
    if cfg!(windows)
        && let Some(prefix) = env::var_os("MINGW_PREFIX")
    {
        let path = PathBuf::from(prefix);
        if !path.is_absolute() || !path.join("bin").is_dir() {
            return Err(
                "Set MINGW_PREFIX to an absolute Windows path or unset it to use the pinned SDK"
                    .into(),
            );
        }
        return Ok(path);
    }
    Ok(sdk::install()?.join("mingw64"))
}

fn configure(cargo: &mut Command, prefix: &Path, bin: &Path) -> Result {
    let mut paths = vec![bin.to_owned()];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let (cc, ar, windres) = if cfg!(windows) {
        ("gcc", "ar", "windres")
    } else {
        (
            "x86_64-w64-mingw32-gcc-posix",
            "x86_64-w64-mingw32-ar",
            "x86_64-w64-mingw32-windres",
        )
    };
    cargo
        .args(["--target", TARGET])
        .env("PATH", env::join_paths(paths)?)
        .env("CC_x86_64_pc_windows_gnu", cc)
        .env("AR_x86_64_pc_windows_gnu", ar)
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER", cc)
        .env("WINDRES", windres)
        .env("PKG_CONFIG_ALLOW_CROSS", "1")
        .env("PKG_CONFIG_PATH", "")
        .env(
            "PKG_CONFIG_LIBDIR",
            env::join_paths([prefix.join("lib/pkgconfig"), prefix.join("share/pkgconfig")])?,
        );
    Ok(())
}

fn runtime(prefix: &Path, objdump: &Path, dir: &Path) -> Result {
    // Imports are case insensitive even when packaging on Linux. Only
    // redistribute libraries from the SDK, never the host's system DLLs.
    let mut dlls = HashMap::new();
    for entry in fs::read_dir(prefix.join("bin"))? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            dlls.insert(
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_ascii_lowercase(),
                path,
            );
        }
    }
    let mut pending = vec![dir.join("Performous.exe")];
    // SDL2-compat opens SDL3 dynamically, outside the import table.
    if prefix.join("lib/pkgconfig/sdl2-compat.pc").exists() {
        pending.push(
            dlls.remove("sdl3.dll")
                .ok_or("SDL2-compat requires SDL3.dll")?,
        );
    }
    while let Some(file) = pending.pop() {
        if file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
        {
            copy(&file, &dir.join(file.file_name().unwrap()))?;
        }
        let output = Command::new(objdump)
            .env("LC_ALL", "C")
            .arg("-p")
            .arg(&file)
            .output()?;
        if !output.status.success() {
            return Err(format!("Cannot read imports of {}", file.display()).into());
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if let Some(name) = line.trim().strip_prefix("DLL Name:")
                && let Some(dep) = dlls.remove(&name.trim().to_ascii_lowercase())
            {
                pending.push(dep);
            }
        }
    }
    let fonts = prefix.join("etc/fonts");
    copy(fonts.join("conf.d"), &dir.join("conf.d"))?;
    let config = fs::read_to_string(fonts.join("fonts.conf"))?.replace(
        "<dir>WINDOWSFONTDIR</dir>",
        "<dir prefix='relative'>./fonts</dir>\n\t<dir>WINDOWSFONTDIR</dir>",
    );
    fs::write(dir.join("fonts.conf"), config)?;
    Ok(())
}

pub(super) fn package(cargo: &mut Command, dir: &Path, installer: bool) -> Result {
    if !installer {
        stage(cargo, dir)?;
        return Ok(());
    }
    // Only include files from this build, even if the destination contains
    // old DLLs or user-added songs.
    let parent = dir.parent().ok_or("Expected a staging directory")?;
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    let payload = temp.path().join("payload");
    let game = stage(cargo, &payload)?;
    installer::create(temp.path(), game.release_version()?)?;
    copy(payload, dir)
}

fn stage(cargo: &mut Command, dir: &Path) -> Result<super::Build> {
    let prefix = setup()?;
    let sdk = prefix.parent().ok_or("Invalid MinGW prefix")?;
    let bin = if cfg!(windows) {
        prefix.join("bin")
    } else {
        sdk.join("usr/bin")
    };
    configure(cargo, &prefix, &bin)?;
    if !cfg!(windows) || env::var_os("MINGW_PREFIX").is_none() {
        cargo.env("PERFORMOUS_AUBIO_SOURCE", sdk.join("source/aubio"));
    }
    let objdump = if cfg!(windows) {
        cargo.env_remove("PKG_CONFIG_SYSROOT_DIR");
        bin.join("objdump.exe")
    } else {
        cargo.env("PKG_CONFIG_SYSROOT_DIR", sdk);
        bin.join("x86_64-w64-mingw32-objdump")
    };
    let game = build(cargo)?;
    copy(&game.executable, &dir.join("Performous.exe"))?;
    install_data(dir, &dir.join("locale"), || {
        if cfg!(windows) {
            Command::new(bin.join("msgfmt.exe"))
        } else {
            let mut command = Command::new(bin.join("msgfmt"));
            command.env("LD_LIBRARY_PATH", sdk.join("usr/lib/x86_64-linux-gnu"));
            command
        }
    })?;
    runtime(&prefix, &objdump, dir)?;
    Ok(game)
}
