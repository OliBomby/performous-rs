//! Installation paths are fixed before logging starts. Resource directories
//! can change after configuration is read. Hold a snapshot only for one
//! operation, without locking out path changes during directory walks.
use super::{
    Backgrounds, Lookup, Name, Roots, backgrounds, roots, system_paths, types::SystemPaths,
};
use crate::logging::{
    record,
    types::{Level, System},
};
use std::io;
use std::sync::{Arc, OnceLock, RwLock};

pub struct Installation {
    paths: SystemPaths,
    active: RwLock<Arc<Roots>>,
}

static INSTALLATION: OnceLock<Installation> = OnceLock::new();

pub(crate) fn bootstrap(shared: &str, locale: &str, roaming: &[u8]) -> io::Result<bool> {
    if INSTALLATION.get().is_some() {
        return Ok(false);
    }
    let app = open_installation(system_paths(shared, locale, roaming)?)?;
    Ok(INSTALLATION.set(app).is_ok())
}

pub(crate) fn open_installation(paths: SystemPaths) -> io::Result<Installation> {
    let app = Installation::new(paths)?;
    app.refresh(Vec::new())?;
    Ok(app)
}

pub(crate) fn installation() -> io::Result<&'static Installation> {
    INSTALLATION
        .get()
        .ok_or_else(|| io::Error::other("Performous data paths have not been initialized."))
}

// Early diagnostics can format paths before bootstrap.
pub(crate) fn locations() -> &'static SystemPaths {
    static EMPTY: OnceLock<SystemPaths> = OnceLock::new();
    INSTALLATION
        .get()
        .map_or_else(|| EMPTY.get_or_init(SystemPaths::default), |app| &app.paths)
}

const BRANCH: &[u8] = "\n             └---".as_bytes();

impl SystemPaths {
    pub(crate) fn label(&self, name: &Name) -> io::Result<Vec<u8>> {
        self.label_bytes(&name.bytes)
    }

    pub(crate) fn label_bytes(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        super::narrow(super::display_path(path, &self.base)?)
    }

    fn report(&self) -> io::Result<Vec<u8>> {
        let mut lines = b"Found system paths:".to_vec();
        for (prefix, dir) in [
            ("base:          ", &self.base),
            ("share:         ", &self.share),
            ("locale:        ", &self.locale),
            ("sysConf:       ", &self.system),
            ("home           ", &self.home),
            ("config:        ", &self.config),
            ("data:          ", &self.data),
            ("cache:         ", &self.cache),
        ] {
            lines.extend_from_slice(BRANCH);
            lines.extend_from_slice(prefix.as_bytes());
            lines.extend(self.label_bytes(dir.as_os_str().as_encoded_bytes())?);
        }
        Ok(lines)
    }
}

impl Installation {
    pub fn configure(
        &self,
        settings: &crate::settings::Registry,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let info = |message: &[u8]| record(System::Filesystem, Level::Info, message);
        info(&self.paths.report()?);
        let mut blank = b"Testing a blank path: ".to_vec();
        blank.extend(self.paths.label(&Name::default())?);
        info(&blank);
        if self.paths.migrated {
            let mut message =
                b"Successfully moved configuration files to their new location, path=".to_vec();
            message.extend(
                self.paths
                    .label_bytes(self.paths.config.as_os_str().as_encoded_bytes())?,
            );
            info(&message);
        }
        let extra = settings.read("paths/system", |list| {
            list.check_list()?;
            Ok(list
                .value
                .text
                .iter()
                .map(|dir| Name {
                    bytes: dir.bytes.clone(),
                })
                .collect())
        })?;
        let mut message = b"Determining data dirs (search path):".to_vec();
        for dir in self.refresh(extra)? {
            message.extend_from_slice(BRANCH);
            message.extend(self.paths.label(&dir)?);
        }
        info(&message);
        Ok(())
    }

    pub(crate) fn label(&self, path: &[u8]) -> io::Result<Vec<u8>> {
        self.paths.label_bytes(path)
    }

    pub(crate) fn theme_path(&self, theme: &str, name: &str) -> io::Result<Vec<u8>> {
        let file = self.resource(theme, name.as_bytes())?;
        if file.bytes.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Cannot find file \"{name}\" in Performous theme or data folders"),
            ));
        }
        Ok(file.bytes)
    }

    pub(crate) fn resource(&self, theme: &str, file: &[u8]) -> io::Result<Name> {
        let result = self.lookup(theme, file)?;
        if result.found.bytes.is_empty() {
            let mut message = b"Unable to locate data file, tried:".to_vec();
            for dir in &result.tried {
                message.push(b'\n');
                message.extend(self.paths.label(dir)?);
            }
            record(System::Filesystem, Level::Error, &message);
        }
        Ok(result.found)
    }

    fn new(paths: SystemPaths) -> io::Result<Self> {
        let initial = roots(&paths.home, Vec::new())?;
        Ok(Self {
            paths,
            active: RwLock::new(Arc::new(initial)),
        })
    }

    fn snapshot(&self) -> Arc<Roots> {
        Arc::clone(&self.active.read().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn candidates(&self, extra: Vec<Name>) -> io::Result<Vec<Name>> {
        self.snapshot()
            .directories(&self.paths.data, &self.paths.share, extra)
    }

    pub fn refresh(&self, extra: Vec<Name>) -> io::Result<Vec<Name>> {
        let ordered = super::resolve_roots(self.candidates(extra)?)?;
        self.publish(&ordered)?;
        Ok(ordered)
    }

    pub fn publish(&self, directories: impl AsRef<[Name]>) -> io::Result<()> {
        let next = roots(&self.paths.home, directories)?;
        *self.active.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(next);
        Ok(())
    }

    pub fn lookup(&self, theme: &str, file: &[u8]) -> io::Result<Lookup> {
        self.snapshot().lookup(theme, file)
    }

    pub fn files(&self, theme: &str, directory: &[u8]) -> io::Result<Vec<Name>> {
        self.snapshot().files(theme, directory)
    }

    pub fn themes(&self) -> io::Result<Vec<Name>> {
        self.snapshot().themes()
    }

    pub fn song_folders(&self, system: &[Name], user: &[Name]) -> io::Result<Vec<Name>> {
        self.snapshot().song_folders(system, user)
    }

    pub fn backgrounds(&self) -> io::Result<Backgrounds> {
        backgrounds(&self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    fn name(s: &str) -> Name {
        PathBuf::from(s).into()
    }

    #[test]
    fn path_diagnostics_preserve_blank_values_spacing_and_order() {
        let paths = SystemPaths {
            base: "base".into(),
            share: "share".into(),
            config: "config".into(),
            ..Default::default()
        };
        let report = String::from_utf8(paths.report().unwrap()).unwrap();
        let fields: Vec<_> = report.split("\n             └---").collect();
        assert_eq!(
            fields,
            [
                "Found system paths:",
                "base:          base",
                "share:         share",
                "locale:        <blank>",
                "sysConf:       <blank>",
                "home           <blank>",
                "config:        config",
                "data:          <blank>",
                "cache:         <blank>",
            ]
        );
    }

    #[test]
    fn theme_paths_select_the_live_theme_and_preserve_missing_file_errors() {
        let search = Installation::new(SystemPaths::default()).unwrap();
        search.publish([name("data")]).unwrap();
        assert_eq!(
            super::super::path(&search.theme_path("default", "sing_score_text.svg").unwrap())
                .unwrap(),
            PathBuf::from("data").join("themes/default/sing_score_text.svg"),
        );
        let missing = search
            .theme_path("default", "no-such-performous-art.svg")
            .unwrap_err();
        assert_eq!(
            missing.to_string(),
            "Cannot find file \"no-such-performous-art.svg\" in Performous theme or data folders"
        );
    }

    #[test]
    fn held_snapshot_stays_valid_while_new_paths_are_published() {
        let search = Installation::new(SystemPaths {
            home: "home".into(),
            data: "data".into(),
            share: "share".into(),
            ..Default::default()
        })
        .unwrap();
        search.publish(vec![name("old"), name("extra")]).unwrap();
        let held = search.snapshot();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let dirs = search.candidates(vec![name("DATADIR/new")]).unwrap();
                assert_eq!(&dirs[..2], &[name("data"), name("share")]);
                assert_eq!(
                    &dirs[dirs.len() - 2..],
                    &[
                        PathBuf::from("old").join("new").into(),
                        PathBuf::from("extra").join("new").into(),
                    ]
                );
                search.publish(vec![name("new")]).unwrap();
            });
        });
        assert_eq!(
            held.directories,
            [PathBuf::from("old"), PathBuf::from("extra")]
        );
        assert_eq!(search.snapshot().directories, [PathBuf::from("new")]);
        assert_eq!(search.snapshot().home, PathBuf::from("home"));
    }
}
