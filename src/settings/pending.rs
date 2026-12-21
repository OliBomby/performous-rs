//! Settings are visited in key order. Apply each side effect before reading
//! the next item, since reopening audio can change the live device settings.
use super::{config_file, language_setting, save, types::*};
use crate::assets::{locations, types::SystemPaths};
use crate::devices::backend;
use crate::logging::{
    record,
    types::{Level, System},
};
use std::io;

pub struct PendingSave {
    system: bool,
    values: Vec<Output>,
}

pub fn pending_save(system: bool) -> Box<PendingSave> {
    Box::new(PendingSave {
        system,
        values: Vec::new(),
    })
}

impl PendingSave {
    pub fn add(&mut self, name: &str, item: &mut Item, language: &str) -> Result<Effect, String> {
        if !item.should_save(name, self.system)? {
            return Ok(Effect::None);
        }

        let mut entry = item
            .value
            .stored_value(name, &item.kind)
            .map_err(|e| e.to_string())?;
        let mut effect = Effect::None;
        match name {
            "audio/backend" => {
                // The menu holds a label index. The file holds a PortAudio host API ID.
                let old = backend(&item.previous)?;
                let new = backend(item.enum_name())?;
                let changed = !item.previous.is_empty() && item.previous != item.enum_name();
                entry.value.numeric = f64::from(if changed { new } else { old });
                if changed {
                    effect = Effect::Restart;
                }
            }
            "game/language" => {
                let setting =
                    language_setting(language, item.enum_name(), !item.previous.is_empty());
                entry.value.numeric = f64::from(setting.id);
                if setting.apply {
                    effect = Effect::Language;
                }
            }
            _ => {}
        }
        if effect != Effect::None {
            let label = item.enum_name().to_owned();
            item.select_enum(&label)?;
        }
        self.values.push(entry);
        Ok(effect)
    }

    pub fn entries(&self) -> &[Output] {
        &self.values
    }

    pub fn write(&self, path: &[u8]) -> std::io::Result<bool> {
        save(path, self.entries())?;
        Ok(!self.values.is_empty())
    }

    // Only a successful system save promotes the live items. The desktop
    // must finish that pass before the old user file is removed.
    pub fn commit(&self) -> Result<bool, String> {
        let paths = locations();
        self.persist(paths, |file| {
            paths.label_bytes(file).map_err(|e| e.to_string())
        })
    }

    fn persist(
        &self,
        paths: &SystemPaths,
        display: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    ) -> Result<bool, String> {
        let file = config_file(paths, self.system).map_err(|e| e.to_string())?;
        let path = file.as_os_str().as_encoded_bytes();
        match self.write(path) {
            Ok(true) => {
                record(
                    System::CONFIG,
                    Level::Notice,
                    b"Configuration saved to file.",
                );
                let label = display(path)?;
                record(
                    System::CONFIG,
                    Level::Info,
                    &[b"Configuration file path=", label.as_slice(), b"."].concat(),
                );
            }
            Ok(false) => record(
                System::CONFIG,
                Level::Notice,
                b"Using default settings, no configuration file needed.",
            ),
            Err(_) => {
                let label = display(path)?;
                record(
                    System::CONFIG,
                    Level::Error,
                    &[b"Configuration failed to save to path=", label.as_slice()].concat(),
                );
                return Err(format!("Unable to save {}", file.display()));
            }
        }
        Ok(self.system)
    }

    pub fn remove_override(&self) -> io::Result<()> {
        self.remove_user_file(locations())
    }

    fn remove_user_file(&self, paths: &SystemPaths) -> io::Result<()> {
        if self.system {
            let path = config_file(paths, false)?;
            if path.try_exists()? {
                if path.symlink_metadata()?.is_dir() {
                    std::fs::remove_dir(path)?;
                } else {
                    std::fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn system_save_precedes_resetting_live_defaults_and_removing_the_user_override() {
        let dir = std::env::temp_dir().join(format!("performous-overrides-{}", std::process::id()));
        let user = dir.join("user");
        let system = dir.join("system");
        let paths = SystemPaths {
            config: user.clone().into(),
            system: system.clone().into(),
            ..Default::default()
        };
        let mut pending = pending_save(false);
        pending.values.push(Output {
            name: "game/on".into(),
            kind: "bool".into(),
            value: Value {
                numeric: 1.0,
                ..Default::default()
            },
            ..Default::default()
        });
        let display = |bytes: &[u8]| Ok(bytes.to_vec());
        assert!(!pending.persist(&paths, display).unwrap());
        pending.remove_user_file(&paths).unwrap();
        let original = fs::read(user.join("config.xml")).unwrap();
        assert!(!system.exists());
        pending.system = true;
        fs::write(&system, b"blocked").unwrap();
        let err = pending.persist(&paths, display).unwrap_err();
        assert_eq!(
            err,
            format!("Unable to save {}", system.join("config.xml").display())
        );
        assert_eq!(fs::read(user.join("config.xml")).unwrap(), original);
        fs::remove_file(&system).unwrap();
        assert!(pending.persist(&paths, display).unwrap());
        assert_eq!(fs::read(system.join("config.xml")).unwrap(), original);
        assert!(user.join("config.xml").is_file());
        pending.remove_user_file(&paths).unwrap();
        assert!(!user.join("config.xml").exists());
        pending.values.clear();
        assert!(
            pending
                .persist(&paths, |_| panic!("no file path in defaults notice"))
                .unwrap()
        );
        assert!(!system.join("config.xml").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
