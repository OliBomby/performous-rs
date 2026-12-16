//! Translate units and toggles for both notifications and the configuration
//! menu. Native directory names can contain arbitrary bytes.
use super::{
    choices::BackendChoice,
    ffi::{DisplayMode, Item, Labels},
};
use std::sync::{LazyLock, Mutex};

// First lookup uses the saved host type. The menu then stores indices.
// Retain that conversion state for subsequent menu and audio restarts.
static BACKEND: LazyLock<Mutex<BackendChoice>> = LazyLock::new(Mutex::default);

// Shipped translations use decimal fields, explicit argument zero or
// literal text. Older percent markers are literals to the native formatter.
// Leave custom field specifications and errors to the same fmt library.
fn substitute_count(mut template: &str, count: usize) -> Option<String> {
    use std::fmt::Write;
    let mut result = String::with_capacity(template.len());
    let mut automatic = None;
    while let Some(index) = template.find(['{', '}']) {
        result.push_str(&template[..index]);
        template = &template[index..];
        if let Some(tail) = template.strip_prefix("{{") {
            result.push('{');
            template = tail;
        } else if let Some(tail) = template.strip_prefix("}}") {
            result.push('}');
            template = tail;
        } else {
            let (field, tail) = template.strip_prefix('{')?.split_once('}')?;
            let auto = match field {
                "" | ":d" => true,
                "0" | "0:d" => false,
                _ => return None,
            };
            // Only index zero is available. Repeats must use explicit indices.
            if automatic.is_some_and(|previous| previous || auto) {
                return None;
            }
            automatic = Some(auto);
            write!(result, "{count}").unwrap();
            template = tail;
        }
    }
    result.push_str(template);
    Some(result)
}

impl Labels {
    pub(crate) fn count_message(&self, key: &str, count: usize) -> Result<String, String> {
        let bytes = self.translate(key.as_bytes()).map_err(|e| e.to_string())?;
        let template = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        if !template.contains(['{', '}']) {
            return Ok(template);
        }
        match substitute_count(&template, count) {
            Some(text) => Ok(text),
            None => self
                .extended_count(&template, count)
                .map_err(|e| e.to_string()),
        }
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
            return Ok(choice.backend_label(index, name).into_bytes());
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
    fn translated_counts_use_the_catalogs_field_spelling() {
        for (template, expected) in [
            ("{:d} items", "23 items"),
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
            assert_eq!(substitute_count(template, 23).as_deref(), Some(expected));
        }
        for extended in ["{0:>8d}", "{0} {}", "{1}", "{", "unmatched }", "{} {}"] {
            assert!(substitute_count(extended, 23).is_none());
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
