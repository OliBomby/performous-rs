//! Install the host tools and shared MinGW libraries into an immutable cache.
use super::{Result, run};
use flate2::read::GzDecoder;
use ruzstd::decoding::StreamingDecoder;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
use tar::Archive;

const LIBRARIES: &str = include_str!("../../../../win32/mingw64/target.lock");
const LINUX: &str = include_str!("../../../../win32/mingw64/linux.lock");
const WINDOWS: &str = include_str!("../../../../win32/mingw64/windows.lock");

fn cache() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("PERFORMOUS_WINDOWS_DEPS_DIR") {
        return Ok(std::path::absolute(dir)?);
    }
    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|p| Path::new(&p).join(".cache")))
    };
    Ok(std::path::absolute(
        base.ok_or("Set PERFORMOUS_WINDOWS_DEPS_DIR")?
            .join("performous/windows-x64-deps"),
    )?)
}

struct Package<'a> {
    hash: &'a str,
    url: &'a str,
    host_tool: bool,
}

fn packages(lock: &str, host_tool: bool) -> impl Iterator<Item = Package<'_>> {
    lock.lines()
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
        .map(move |s| {
            let (hash, url) = s.split_once(' ').expect("Expected SHA-256 and URL");
            Package {
                hash,
                url,
                host_tool,
            }
        })
}

fn verify(package: &Package<'_>, bytes: &[u8]) -> Result {
    if format!("{:x}", Sha256::digest(bytes)) != package.hash {
        return Err(format!("Checksum mismatch for {}", package.url).into());
    }
    Ok(())
}

// Host packages include the compiler and command-line tools. From target
// packages we need the headers, libraries and runtime configuration only.
fn needed(path: &Path, host_tool: bool) -> bool {
    if host_tool {
        return path.starts_with("mingw64");
    }
    path.starts_with("mingw64/include")
        || path.starts_with("mingw64/lib")
        || path.starts_with("mingw64/etc")
        || (path.starts_with("mingw64/bin")
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("dll")))
}

fn unpack(package: &Package<'_>, archive: &Path, root: &Path) -> Result {
    let bytes = fs::read(archive)?;
    verify(package, &bytes)?;
    if package.url.ends_with(".deb") {
        run(Command::new("dpkg-deb").arg("-x").arg(archive).arg(root))?;
    } else if package.url.ends_with(".pkg.tar.zst") {
        let mut tar = Archive::new(StreamingDecoder::new(bytes.as_slice())?);
        for entry in tar.entries()? {
            let mut entry = entry?;
            if needed(&entry.path()?, package.host_tool) {
                entry.unpack_in(root)?;
            }
        }
    } else if package
        .url
        .starts_with("https://codeload.github.com/performous/aubio/tar.gz/")
    {
        let source = root.join("source");
        Archive::new(GzDecoder::new(bytes.as_slice())).unpack(&source)?;
        let revision = package.url.rsplit('/').next().unwrap();
        fs::rename(
            source.join(format!("aubio-{revision}")),
            source.join("aubio"),
        )?;
    } else {
        return Err(format!("Unsupported SDK package {}", package.url).into());
    }
    Ok(())
}

pub(super) fn install() -> Result<PathBuf> {
    let cache = cache()?;
    let host = if cfg!(windows) { WINDOWS } else { LINUX };
    let hash = Sha256::new()
        .chain_update(host)
        .chain_update(LIBRARIES)
        .finalize();
    let dir = cache.join(format!("{}-{hash:.16x}", env::consts::OS));
    if dir.is_dir() {
        return Ok(dir);
    }

    fs::create_dir_all(&cache)?;
    let staging = tempfile::tempdir_in(&cache)?;
    let root = staging.path().join("sdk");
    fs::create_dir(&root)?;
    let packages: Vec<_> = packages(host, true)
        .chain(packages(LIBRARIES, false))
        .collect();
    for (i, batch) in packages.chunks(8).enumerate() {
        eprintln!(
            "Installing Windows SDK packages {}/{}",
            i * 8 + batch.len(),
            packages.len()
        );
        let mut curl = Command::new("curl");
        curl.current_dir(staging.path()).args([
            "--disable",
            "--parallel",
            "--fail-early",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--retry",
            "3",
            "--max-time",
            "180",
        ]);
        for (index, package) in batch.iter().enumerate() {
            curl.arg("--output").arg(index.to_string()).arg(package.url);
        }
        run(&mut curl)?;
        for (index, package) in batch.iter().enumerate() {
            let archive = staging.path().join(index.to_string());
            unpack(package, &archive, &root)
                .map_err(|e| format!("Failed to install {}: {e}", package.url))?;
            fs::remove_file(archive)?;
        }
    }

    // Only publish complete installations. Another build can finish first.
    if let Err(e) = fs::rename(&root, &dir)
        && !dir.is_dir()
    {
        return Err(e.into());
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bundle_target_libraries_and_host_tools() {
        assert!(needed(Path::new("mingw64/bin/gcc.exe"), true));
        assert!(needed(Path::new("mingw64/bin/SDL3.dll"), false));
        assert!(needed(
            Path::new("mingw64/lib/pkgconfig/portmidi.pc"),
            false
        ));
        assert!(needed(Path::new("mingw64/etc/fonts/fonts.conf"), false));
        assert!(!needed(Path::new("mingw64/bin/ffmpeg.exe"), false));
        assert!(!needed(Path::new(".PKGINFO"), true));
    }

    #[test]
    fn reject_corrupt_packages() {
        let package = Package {
            hash: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            url: "https://example.org/package.deb",
            host_tool: true,
        };
        verify(&package, b"abc").unwrap();
        assert!(verify(&package, b"ab").is_err());
    }
}
