use super::{Result, build, copy, install_data};
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn sdk() -> Result<PathBuf> {
    let path = env::var_os("PERFORMOUS_WINDOWS_DEPS_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            let cache = env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .or_else(|| env::var_os("HOME").map(|p| Path::new(&p).join(".cache")))?;
            Some(cache.join("performous/windows-x64-deps"))
        })
        .ok_or("Set PERFORMOUS_WINDOWS_DEPS_DIR")?;
    path.canonicalize().map_err(|e| {
        format!(
            "{}: {e}. Run python3 win32/mingw64/linux-deps.py first",
            path.display()
        )
        .into()
    })
}

fn cross_compile(cargo: &mut Command, sdk: &Path) -> Result {
    let mut paths = vec![sdk.join("usr/bin"), sdk.join("host-tools")];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    let cc = "x86_64-w64-mingw32-gcc-posix";
    cargo
        .args(["--target", "x86_64-pc-windows-gnu"])
        .env("PATH", env::join_paths(paths)?)
        .env("CC_x86_64_pc_windows_gnu", cc)
        .env("AR_x86_64_pc_windows_gnu", "x86_64-w64-mingw32-ar")
        .env("CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER", cc)
        .env("WINDRES", "x86_64-w64-mingw32-windres")
        .env("PERFORMOUS_AUBIO_SOURCE", sdk.join("source/aubio"))
        .env("PKG_CONFIG_ALLOW_CROSS", "1")
        .env("PKG_CONFIG_PATH", "")
        .env("PKG_CONFIG_SYSROOT_DIR", sdk)
        .env(
            "PKG_CONFIG_LIBDIR",
            env::join_paths([
                sdk.join("mingw64/lib/pkgconfig"),
                sdk.join("mingw64/share/pkgconfig"),
            ])?,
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

pub(super) fn package(cargo: &mut Command, dir: &Path) -> Result {
    let (prefix, objdump, msgfmt) = if cfg!(windows) {
        (
            PathBuf::from(
                env::var_os("MINGW_PREFIX")
                    .ok_or("Set MINGW_PREFIX to the MinGW installation directory")?,
            ),
            PathBuf::from("objdump"),
            PathBuf::from("msgfmt"),
        )
    } else {
        let sdk = sdk()?;
        cross_compile(cargo, &sdk)?;
        (
            sdk.join("mingw64"),
            sdk.join("usr/bin/x86_64-w64-mingw32-objdump"),
            sdk.join("host-tools/msgfmt"),
        )
    };
    copy(build(cargo)?, &dir.join("Performous.exe"))?;
    install_data(dir, &dir.join("locale"), &msgfmt)?;
    runtime(&prefix, &objdump, dir)
}
