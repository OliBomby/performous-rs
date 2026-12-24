//! Settings whose choices depend on installed resources and audio devices.
use super::{language_value, types::*};
use crate::{assets::types::Name, devices::backend};

impl Item {
    pub(super) fn theme_choices(&mut self, themes: Vec<Name>) -> Result<(), String> {
        for theme in themes {
            self.add_enum(std::str::from_utf8(&theme.bytes).map_err(|e| e.to_string())?);
        }
        // The schema uses a sentinel because the default's index depends on
        // installed themes. Resolve it for both reset shortcuts as well.
        let control = &mut self.value;
        let default = control.labels.iter().position(|name| name == "default");
        for value in [
            &mut control.current,
            &mut control.system,
            &mut control.factory,
        ] {
            if let Setting::Count(index) = value
                && (*index == 1337 || usize::from(*index) >= control.labels.len())
            {
                *index = default.ok_or("Default theme not found")? as u16;
            }
        }
        self.publish();
        Ok(())
    }

    pub(crate) fn install_languages(&mut self, languages: &[Language]) -> Result<(), String> {
        for language in languages {
            self.add_enum(&language.name);
        }
        let initial = language_value(self.enum_name()).to_owned();
        self.select_initial(&initial)
    }

    /// Convert saved PortAudio IDs to menu positions once, including both
    /// reset values. An unavailable backend falls back to the Auto row.
    pub(crate) fn install_backends(&mut self, names: &[String]) -> Result<(), String> {
        self.count()?;
        self.add_enum("Auto");
        for name in names {
            self.add_enum(name);
        }
        let control = &mut self.value;
        for value in [
            &mut control.current,
            &mut control.system,
            &mut control.factory,
        ] {
            if let Setting::Count(id) = value {
                *id = control
                    .labels
                    .iter()
                    .position(|label| backend(label) == Ok(i32::from(*id)))
                    .unwrap_or(0) as u16;
            }
        }
        self.previous = self.enum_name().to_owned();
        Ok(())
    }

    pub fn select_initial(&mut self, label: &str) -> Result<(), String> {
        self.select_enum(label)?;
        label.clone_into(&mut self.previous);
        Ok(())
    }

    pub fn select_enum(&mut self, label: &str) -> Result<(), String> {
        let index = self
            .value
            .labels
            .iter()
            .position(|name| name == label)
            .ok_or_else(|| format!("Enum value {label} not found in {}", self.short_desc))?;
        self.set_count(index as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{blank_item, languages};

    #[test]
    fn sentinel_selects_default_by_name_and_language_keeps_its_initial_label() {
        let mut theme = blank_item("uint");
        theme.set_count(1337).unwrap();
        theme.value.system = Setting::Count(42); // A theme that is no longer installed.
        theme.value.factory = Setting::Count(1337);
        theme
            .theme_choices(vec![
                Name {
                    bytes: b"classic".to_vec(),
                },
                Name {
                    bytes: b"default".to_vec(),
                },
            ])
            .unwrap();
        assert_eq!(theme.count().unwrap(), 1);
        assert!(theme.previous.is_empty());
        for factory in [false, true] {
            theme.select_enum("classic").unwrap();
            theme.restore(factory);
            assert_eq!(theme.enum_name(), "default");
        }
        let mut locale = blank_item("uint");
        locale.name = "game/language".into();
        locale.set_count(1337).unwrap();
        locale.install_languages(&languages()).unwrap();
        assert_eq!(locale.previous, "Auto");
        assert_eq!(locale.count().unwrap(), 0);
        locale.set_count(12).unwrap();
        locale.install_languages(&languages()).unwrap();
        assert_eq!(locale.previous, "Dutch");
        assert_eq!(locale.value.labels.len(), languages().len());
    }

    #[test]
    fn numeric_host_becomes_a_label_index_then_tracks_the_selected_api() {
        let mut entry = Entry {
            kind: "uint".into(),
            ..Default::default()
        };
        entry.current.numeric = 13.;
        entry.system.numeric = 16.;
        entry.factory.numeric = 1337.;
        let mut item = crate::settings::item(entry);
        item.install_backends(&["MME".into(), "Windows WASAPI".into(), "PulseAudio".into()])
            .unwrap();
        assert_eq!(item.count().unwrap(), 2);
        assert_eq!(backend(item.enum_name()), Ok(13));
        item.change(-1);
        assert_eq!(backend(item.enum_name()), Ok(2));
        // The WASAPI menu index happens to equal the MME driver ID.
        item.change(1);
        assert_eq!(backend(item.enum_name()), Ok(13));
        item.restore(false);
        assert_eq!(item.enum_name(), "PulseAudio");
        assert_eq!(backend(item.enum_name()), Ok(16));
        item.restore(true);
        assert_eq!(item.enum_name(), "Auto");
        assert_eq!(backend(item.enum_name()), Ok(1337));
        assert_eq!(item.previous, "Windows WASAPI");
    }
}
