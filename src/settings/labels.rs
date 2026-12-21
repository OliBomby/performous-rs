//! Translate units and toggles for both notifications and the configuration
//! menu. Native directory names can contain arbitrary bytes.
#[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
use super::ffi::Labels;
use super::{
    choices::BackendChoice,
    ffi::{DisplayMode, Item},
};
use crate::fields::substitute_count;
use std::sync::{LazyLock, Mutex};

// First lookup uses the saved host type. The menu then stores indices.
// Retain that conversion state for subsequent menu and audio restarts.
static BACKEND: LazyLock<Mutex<BackendChoice>> = LazyLock::new(Mutex::default);

// The live catalog is Rust-owned. Only scripted frames replace the
// translator and supply a different device catalog.
#[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
pub struct Labels;

#[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
pub fn config_labels() -> Result<&'static Labels, crate::HostError> {
    Ok(&Labels)
}

impl Labels {
    #[cfg(all(feature = "desktop-sdl", not(feature = "native-tests")))]
    pub(crate) fn audio_apis(
        &self,
    ) -> Result<&'static crate::devices::ffi::Discovery, crate::HostError> {
        #[cfg(feature = "portaudio")]
        return Ok(&crate::devices::ffi::Discovery);
        #[cfg(not(feature = "portaudio"))]
        super::locale::ffi::desktop_apis()
    }

    pub(crate) fn translate(&self, key: &[u8]) -> Result<Vec<u8>, crate::HostError> {
        #[cfg(feature = "native-tests")]
        if self.scripted_labels() {
            return self.scripted_translation(key);
        }
        Ok(super::messages::bytes(key))
    }

    pub(crate) fn count_message(&self, key: &str, count: usize) -> Result<String, String> {
        let bytes = self.translate(key.as_bytes()).map_err(|e| e.to_string())?;
        let template = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        if !template.contains(['{', '}']) {
            return Ok(template);
        }
        substitute_count(&template, count)
    }
}

impl Item {
    pub(crate) fn localized(
        &self,
        translate: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
        count: impl FnOnce(usize) -> Result<Vec<u8>, String>,
    ) -> Result<Vec<u8>, String> {
        let value = self.display()?;
        match value.mode {
            DisplayMode::Enabled => translate(b"Enabled"),
            DisplayMode::Disabled => translate(b"Disabled"),
            DisplayMode::Count => count(self.value.text.len()),
            DisplayMode::Number => {
                let mut bytes = value.bytes;
                bytes.extend(translate(self.unit.as_bytes())?);
                Ok(bytes)
            }
            DisplayMode::Literal => Ok(value.bytes),
            _ => Err("Invalid config display mode".into()),
        }
    }

    pub fn label(&self, labels: &Labels) -> Result<Vec<u8>, String> {
        if self.name == "audio/backend" {
            let (id, choice) = {
                let mut choice = BACKEND.lock().unwrap_or_else(|e| e.into_inner());
                (choice.resolve(self)?, *choice)
            };
            let host = labels.audio_apis().map_err(|e| e.to_string())?;
            let (index, name) = crate::devices::backend_name(host, id)?;
            return Ok(choice.backend_label(index, name.as_deref()).into_bytes());
        }
        self.localized(
            |key| labels.translate(key).map_err(|e| e.to_string()),
            |n| {
                labels
                    .count_message("{:d} items", n)
                    .map(String::into_bytes)
            },
        )
    }

    // The configuration menu looks up the completed label too, including
    // enum names. Flash messages use just the first translation pass.
    pub(crate) fn menu_label(&self, labels: &Labels) -> Result<Vec<u8>, String> {
        labels
            .translate(&self.label(labels)?)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::blank_item;

    fn localized(item: &Item) -> Vec<u8> {
        item.localized(
            |key| Ok([b"_" as &[u8], key].concat()),
            |n| Ok(format!("N={n}").into_bytes()),
        )
        .unwrap()
    }

    #[test]
    fn localized_counts_use_the_same_decimal_digits_in_all_menus() {
        let template = "{0:L} {0:LX} {0:Ld}";
        assert_eq!(
            substitute_count(template, 12345).unwrap(),
            "12345 12345 12345"
        );
    }

    #[test]
    fn translated_counts_use_the_catalogs_field_spelling() {
        for (template, expected) in [
            ("{:d} items", "23 items"),
            ("{0:>8d}", "      23"),
            ("{:06d}", "000023"),
            ("{0:*>7d}", "*****23"),
            ("{0:*^7}!", "**23***!"),
            ("{0:#06X} {0:#o} {0:b}", "0X0017 027 10111"),
            ("{0:0{0}d}", "00000000000000000000023"),
            ("{0:🟩<4}", "23🟩🟩"),
            (
                "Du hast {0} Punkte erreicht!",
                "Du hast 23 Punkte erreicht!",
            ),
            (
                "Laden beendet!\n{0} Songs geladen.",
                "Laden beendet!\n23 Songs geladen.",
            ),
            ("{0} of {0:d}", "23 of 23"),
            ("{} songs", "23 songs"),
            ("{{{0}}}", "{23}"),
            (
                "Klaar met laden!\n %d nummers geladen.",
                "Klaar met laden!\n %d nummers geladen.",
            ),
            ("%1%点をとりました", "%1%点をとりました"),
        ] {
            assert_eq!(substitute_count(template, 23).as_deref(), Ok(expected));
        }
        for extended in ["{0} {}", "{1}", "{", "unmatched }", "{} {}"] {
            assert!(substitute_count(extended, 23).is_err());
        }
    }

    #[test]
    fn only_units_and_toggle_labels_are_translated_in_notifications() {
        let mut volume = blank_item("uint");
        volume.unit = "%".into();
        volume.value.current.count = 65;
        assert_eq!(localized(&volume), b"65_%");
        let mut toggle = blank_item("bool");
        assert_eq!(localized(&toggle), b"_Disabled");
        toggle.value.current.flag = true;
        assert_eq!(localized(&toggle), b"_Enabled");
        let mut list = blank_item("string_list");
        assert_eq!(localized(&list), b"N=0");
        list.value.append(b"path\xff");
        assert_eq!(localized(&list), b"{path\xff}");
        list.value.append(b"second");
        assert_eq!(localized(&list), b"N=2");
    }
}
