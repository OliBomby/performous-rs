//! Installation discovery and per-platform storage used before settings load.
use super::{path, types::SystemPaths};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const MISSING: &str = "Unable to find Performous data files. Install properly or set environment variable PERFORMOUS_ROOT.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    Unix,
    Mac,
    Windows,
}

impl Platform {
    fn host() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Unix
        }
    }

    fn start<'a>(self, exe: &'a Path, root: Option<&'a Path>) -> io::Result<&'a Path> {
        if self == Self::Mac
            && let Some(bundle) = exe.ancestors().nth(3)
            && bundle.extension().is_some_and(|s| s == "app")
        {
            return Ok(bundle);
        }
        let depth = if self == Self::Windows { 1 } else { 2 };
        root.or_else(|| exe.ancestors().nth(depth))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, MISSING))
    }
}

fn install(start: &Path, shared: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let mut infixes = [Path::new(""), Path::new("data"), shared];
    infixes.sort_unstable();
    let canonical = dunce::canonicalize(start)?;
    for base in canonical.ancestors() {
        for infix in infixes {
            let dir = base.join(infix);
            if dir.join("config").join("schema.xml").try_exists()? {
                return Ok((base.into(), dir));
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, MISSING))
}

fn locale(platform: Platform, base: &Path, installed: &Path) -> PathBuf {
    let folder = base.file_name().unwrap_or_default();
    let build = folder == "build"
        || (platform == Platform::Windows
            && regex::Regex::new(r"x[0-9]{2}-([Dd]ebug|[Rr]elease)")
                .expect("valid build directory pattern")
                .is_match(&folder.to_string_lossy()));
    if build && base.join("lang").exists() {
        return base.join("lang");
    }
    let dir = base.join(installed);
    if dir.exists() { dir } else { PathBuf::new() }
}

pub fn system_paths(
    shared: &str,
    installed_locale: &str,
    roaming: &[u8],
) -> io::Result<SystemPaths> {
    let platform = Platform::host();
    let exe = env::current_exe()?;
    let root = env::var_os("PERFORMOUS_ROOT").map(PathBuf::from);
    let home = PathBuf::from(
        env::var_os(if platform == Platform::Windows {
            "USERPROFILE"
        } else {
            "HOME"
        })
        .unwrap_or_default(),
    );
    let (base, share) = install(platform.start(&exe, root.as_deref())?, Path::new(shared))?;
    let locale = locale(platform, &base, Path::new(installed_locale));
    let (system, config, data, cache) = match platform {
        Platform::Windows => {
            let config = path(roaming)?.join("performous");
            let system = exe
                .parent()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, MISSING))?
                .join("config");
            (system, config.clone(), config.clone(), config.join("cache"))
        }
        Platform::Mac => (
            PathBuf::from("/Library/Preferences/Performous"),
            home.join("Library/Preferences/Performous"),
            share.clone(),
            home.join("Library/Caches/Performous"),
        ),
        Platform::Unix => {
            let config = env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".config"));
            // Performous historically uses XDG_DATA_HOME for both data and
            // cache when set, and two distinct paths when it is absent.
            let data = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
            (
                PathBuf::from("/etc/xdg/performous"),
                config.join("performous"),
                data.clone()
                    .unwrap_or_else(|| home.join(".local"))
                    .join("performous"),
                data.unwrap_or_else(|| home.join(".cache"))
                    .join("performous"),
            )
        }
    };
    let migrated = if platform == Platform::Mac {
        let old = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("performous");
        migrate(&old, &config)?
    } else {
        false
    };
    Ok(SystemPaths {
        base: base.into(),
        share: share.into(),
        locale: locale.into(),
        system: system.into(),
        home: home.into(),
        config: config.into(),
        data: data.into(),
        cache: cache.into(),
        migrated,
    })
}

// Only move the Performous directory. A shared XDG directory can contain
// settings for unrelated applications. Keep any existing destination intact.
fn migrate(old: &Path, config: &Path) -> io::Result<bool> {
    if !old.is_dir() || old.is_symlink() || config.try_exists()? {
        return Ok(false);
    }
    if let Some(parent) = config.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(old, config)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundle_precedes_root_and_windows_starts_next_to_the_executable() {
        let root = Path::new("root");
        let binary = Path::new("opt/Performous.app/Contents/MacOS/performous");
        assert_eq!(
            Platform::Mac.start(binary, Some(root)).unwrap(),
            Path::new("opt/Performous.app")
        );
        assert_eq!(Platform::Unix.start(binary, Some(root)).unwrap(), root);
        let path = Path::new("opt/bin/performous");
        assert_eq!(Platform::Mac.start(path, None).unwrap(), Path::new("opt"));
        assert_eq!(
            Platform::Windows.start(path, None).unwrap(),
            Path::new("opt/bin")
        );
    }
    #[test]
    fn searches_upward_and_prefers_build_catalogues_and_the_first_schema() {
        let temp = env::temp_dir().join(format!("performous-bootstrap-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let base = temp.join("x64-Release-install");
        let start = base.join("bin/tools");
        fs::create_dir_all(&start).unwrap();
        for dir in ["data", "share/games/performous", ""] {
            let file = base.join(dir).join("config/schema.xml");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"").unwrap();
        }
        fs::create_dir_all(base.join("lang")).unwrap();
        fs::create_dir_all(base.join("share/locale")).unwrap();
        let (found, share) = install(&start, Path::new("share/games/performous")).unwrap();
        assert_eq!(found, dunce::canonicalize(&base).unwrap());
        assert_eq!(share, found);
        assert_eq!(
            locale(Platform::Windows, &base, Path::new("share/locale")),
            base.join("lang")
        );
        assert_eq!(
            locale(Platform::Unix, &base, Path::new("share/locale")),
            base.join("share/locale")
        );
        fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn mac_migration_leaves_other_apps_and_existing_preferences_alone() {
        let temp = env::temp_dir().join(format!("performous-migration-{}", std::process::id()));
        fs::create_dir(&temp).unwrap();
        let dir = temp.join("xdg");
        let old = dir.join("performous");
        let config = temp.join("Library/Preferences/Performous");
        fs::create_dir_all(&old).unwrap();
        fs::write(dir.join("unrelated"), b"keep").unwrap();
        fs::write(old.join("config.xml"), b"first").unwrap();
        assert!(migrate(&old, &config).unwrap());
        assert!(!old.exists());
        fs::create_dir(&old).unwrap();
        fs::write(old.join("config.xml"), b"second").unwrap();
        assert!(!migrate(&old, &config).unwrap());
        assert_eq!(fs::read(config.join("config.xml")).unwrap(), b"first");
        assert_eq!(fs::read(old.join("config.xml")).unwrap(), b"second");
        assert_eq!(fs::read(dir.join("unrelated")).unwrap(), b"keep");
        fs::remove_dir_all(temp).unwrap();
    }
}
