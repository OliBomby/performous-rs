//! Settings whose choices depend on installed resources and audio devices.
use super::{language_value, types::*};
use crate::{
    assets::types::Name,
    devices::backend,
    logging::{
        record,
        types::{Level, System},
    },
};

impl Item {
    pub(super) fn theme_choices(&mut self, themes: Vec<Name>) -> Result<(), String> {
        for theme in themes {
            self.add_enum(std::str::from_utf8(&theme.bytes).map_err(|e| e.to_string())?);
        }
        if self.value.current.count == 1337 {
            self.select_enum("default")?;
        }
        Ok(())
    }

    pub fn install_languages(&mut self, languages: &[Language]) -> Result<(), String> {
        for language in languages {
            self.add_enum(&language.name);
        }
        let initial = language_value(self.enum_name()).to_owned();
        self.select_initial(&initial)
    }

    pub fn add_backends(&mut self, names: &[String]) {
        for name in names {
            self.add_enum(name);
        }
    }

    pub fn select_initial(&mut self, label: &str) -> Result<(), String> {
        self.select_enum(label)?;
        label.clone_into(&mut self.previous);
        Ok(())
    }

    pub fn select_enum(&mut self, label: &str) -> Result<(), String> {
        self.value
            .select_label(label)
            .then_some(())
            .ok_or_else(|| format!("Enum value {label} not found in {}", self.short_desc))
    }
}

#[derive(Default, Clone, Copy)]
pub(super) struct BackendChoice {
    initialized: bool,
    id: i32,
}

impl BackendChoice {
    // At startup the configuration holds the numeric PortAudio type.
    // Once the menu has selected a label, its value is a menu index.
    // The original compares the last resolved type against that index.
    pub fn resolve(&mut self, item: &Item) -> Result<i32, &'static str> {
        let value = i32::from(item.value.current.count);
        if !self.initialized {
            self.id = value;
            self.initialized = true;
        } else if self.id != value {
            self.id = backend(item.enum_name())?;
        }
        Ok(self.id)
    }

    pub fn backend_label(&self, index: i32, name: Option<&str>) -> String {
        let auto = self.id == 1337;
        if auto {
            record(System::AUDIO, Level::Info, b"Trying the selected Portaudio backend... not found; but this is normal if 'Auto' is selected.");
        } else {
            record(
                System::AUDIO,
                Level::Info,
                format!("Trying the selected Portaudio backend... found at index: {index}")
                    .as_bytes(),
            );
        }
        if !auto && name.is_none() {
            record(System::AUDIO, Level::Warning, b"Currently selected audio backend is unavailable on this system, will default to Auto.");
            return "Auto".to_owned();
        }
        let label = if auto { "Auto" } else { name.unwrap_or("Auto") };
        record(
            System::AUDIO,
            Level::Info,
            format!("Currently selected audio backend is: {label}").as_bytes(),
        );
        label.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{blank_item, languages};

    #[test]
    fn sentinel_selects_default_by_name_and_language_keeps_its_initial_label() {
        let mut theme = blank_item("uint");
        theme.value.current.count = 1337;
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
        assert_eq!(theme.value.current.count, 1);
        assert!(theme.previous.is_empty());
        let mut locale = blank_item("uint");
        locale.name = "game/language".into();
        locale.value.current.count = 1337;
        locale.install_languages(&languages()).unwrap();
        assert_eq!(locale.previous, "Auto");
        assert_eq!(locale.value.current.count, 0);
        locale.value.current.count = 12;
        locale.install_languages(&languages()).unwrap();
        assert_eq!(locale.previous, "Dutch");
        assert_eq!(locale.value.labels.len(), languages().len());
    }

    #[test]
    fn numeric_host_becomes_a_label_index_then_tracks_the_selected_api() {
        let mut item = blank_item("uint");
        item.value.current.count = 13;
        item.add_enum("Auto");
        item.add_backends(&["MME".into(), "Windows WASAPI".into()]);
        let mut choice = BackendChoice::default();
        assert_eq!(choice.resolve(&item), Ok(13));
        item.select_initial(&choice.backend_label(4, Some("Windows WASAPI")))
            .unwrap();
        assert_eq!(item.value.current.count, 2);
        assert_eq!(choice.resolve(&item), Ok(13));
        item.change(-1);
        assert_eq!(choice.resolve(&item), Ok(2));
        assert_eq!(choice.backend_label(-1, None), "Auto");
        item.change(-1);
        assert_eq!(choice.resolve(&item), Ok(1337));
        assert_eq!(choice.backend_label(-1, None), "Auto");
        assert_eq!(item.previous, "Windows WASAPI");
    }
}
