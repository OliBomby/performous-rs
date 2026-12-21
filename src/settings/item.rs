//! Schema metadata and live controls stay together after importing the layers.
//! Only the UI translates units, toggles and counts. Text values may contain
//! native filenames that are not UTF-8.
use super::{control, format_number, scalar, types::*};

pub fn blank_item(kind: &str) -> Item {
    item(Entry {
        kind: kind.into(),
        step: 1.,
        multiplier: 1.,
        ..Entry::default()
    })
}

pub fn item(mut entry: Entry) -> Item {
    let value = control(&mut entry);
    let result = Item {
        name: entry.name,
        kind: entry.kind,
        short_desc: entry.short_desc,
        long_desc: entry.long_desc,
        unit: entry.unit,
        multiplier: entry.multiplier,
        bounds: Bounds {
            minimum: entry.minimum,
            maximum: entry.maximum,
            step: entry.step,
        },
        value,
        previous: String::new(),
    };
    result.publish();
    result
}

impl Item {
    fn publish(&self) {
        self.value.notify(&self.name, &self.kind);
    }

    pub fn change(&mut self, direction: i32) {
        self.value.advance(&self.kind, direction, self.bounds);
        self.publish();
    }

    pub fn edit(&mut self, edit: &Edit) {
        self.value.adjust(edit, self.bounds);
        self.publish();
    }

    pub fn set_number(&mut self, number: f64) {
        self.value.current = scalar(&self.kind, number);
        self.publish();
    }

    pub fn restore(&mut self, factory: bool) {
        self.value.reset(factory);
        self.publish();
    }

    pub fn at_default(&self, factory: bool) -> Result<bool, String> {
        match self.kind.as_str() {
            "option_list" => Ok(false),
            "string" | "string_list" | "bool" | "int" | "uint" | "float" => {
                Ok(self.value.is_default(factory))
            }
            other => Err(format!(
                "ConfigItem::is_default doesn't know type '{other}'"
            )),
        }
    }

    pub fn adjustable(&self) -> bool {
        self.kind != "option_list" || self.value.text.len() > 1
    }

    pub fn remembers(&self) -> bool {
        matches!(self.name.as_str(), "audio/backend" | "graphic/stereo3d")
    }

    pub fn menu_change(&mut self, direction: i32, previous: &str) -> Effect {
        if self.remembers() {
            previous.clone_into(&mut self.previous);
        }
        if direction != 0 {
            self.change(direction.signum());
        }
        match self.name.as_str() {
            "game/language" => Effect::Language,
            "graphic/stereo3d" => Effect::Shaders,
            _ => Effect::None,
        }
    }

    pub fn should_save(&self, key: &str, system: bool) -> Result<bool, String> {
        Ok(!self.at_default(system)? || matches!(key, "audio/backend" | "graphic/stereo3d"))
    }

    pub fn add_enum(&mut self, label: &str) {
        self.bounds = Bounds {
            minimum: 0.,
            maximum: f64::from(self.value.add_label(label)),
            step: 1.,
        };
    }

    pub fn enum_name(&self) -> &str {
        self.value
            .labels
            .get(usize::from(self.value.current.count))
            .map_or("", String::as_str)
    }

    pub fn display(&self) -> Result<DisplayValue, String> {
        use DisplayMode as Mode;
        let v = &self.value;
        let mut mode = Mode::Literal;
        let bytes = match self.kind.as_str() {
            "uint" if self.name == "game/language" => {
                super::language_value(self.enum_name()).as_bytes().to_vec()
            }
            "uint" if usize::from(v.current.count) < v.labels.len() => {
                self.enum_name().as_bytes().to_vec()
            }
            "int" | "uint" | "float" => {
                mode = Mode::Number;
                format_number(
                    v.current.number(&self.kind),
                    self.multiplier,
                    self.bounds.step,
                )
                .into_bytes()
            }
            "bool" => {
                mode = if v.current.flag {
                    Mode::Enabled
                } else {
                    Mode::Disabled
                };
                Vec::new()
            }
            "string" | "option_list" => {
                let index = if self.kind == "string" {
                    0
                } else {
                    usize::from(v.selection)
                };
                v.text
                    .get(index)
                    .ok_or("rust::Vec index out of bounds")?
                    .bytes
                    .clone()
            }
            "string_list" if v.text.len() == 1 => {
                let text = &v.text[0].bytes;
                let mut out = Vec::with_capacity(text.len() + 2);
                out.push(b'{');
                out.extend_from_slice(text);
                out.push(b'}');
                out
            }
            "string_list" => {
                mode = Mode::Count;
                Vec::new()
            }
            other => return Err(format!("ConfigItem::getValue doesn't know type '{other}'")),
        };
        Ok(DisplayValue { mode, bytes })
    }
}
