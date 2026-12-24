//! Schema metadata and live controls stay together after importing the layers.
//! Only the UI translates units, toggles and counts. Text values may contain
//! native filenames that are not UTF-8.
use super::{control, format_number, publish, types::*};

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
    pub(super) fn publish(&self) {
        if matches!(
            self.value.current,
            Setting::Flag(_) | Setting::Count(_) | Setting::Decimal(_)
        ) {
            publish(&self.name, self.value.current.number());
        }
    }

    pub fn change(&mut self, direction: i32) {
        self.value.advance(direction, self.bounds);
        self.publish();
    }

    pub fn restore(&mut self, factory: bool) {
        self.value.reset(factory);
        self.publish();
    }

    pub fn at_default(&self, factory: bool) -> Result<bool, String> {
        match self.value.current {
            Setting::Options => Ok(false),
            Setting::Missing => Err(format!("Missing setting {}", self.name)),
            _ => Ok(self.value.is_default(factory)),
        }
    }

    pub fn adjustable(&self) -> bool {
        self.value.current != Setting::Options || self.value.text.len() > 1
    }

    pub fn needs_previous_label(&self) -> bool {
        // Audio restarts on save. Keep the running backend across menu edits.
        matches!(self.name.as_str(), "graphic/stereo3d" | "game/theme")
            || (self.name == "audio/backend" && self.previous.is_empty())
    }

    pub fn menu_change(&mut self, direction: i32, previous: &str) -> Effect {
        if direction != 0 {
            self.change(direction.signum());
        }
        self.menu_effect(previous)
    }

    pub(crate) fn menu_reset(&mut self, factory: bool, previous: &str) -> Effect {
        self.restore(factory);
        self.menu_effect(previous)
    }

    fn menu_effect(&mut self, previous: &str) -> Effect {
        if self.needs_previous_label() {
            previous.clone_into(&mut self.previous);
        }
        match self.name.as_str() {
            "game/language" => Effect::Language,
            "game/theme" if self.enum_name() != previous => Effect::Theme,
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
        let Setting::Count(index) = self.value.current else {
            return "";
        };
        self.value
            .labels
            .get(usize::from(index))
            .map_or("", String::as_str)
    }

    pub fn display(&self) -> Result<DisplayValue, String> {
        use DisplayMode as Mode;
        use Setting::*;
        let v = &self.value;
        let mut mode = Mode::Literal;
        let bytes = match v.current {
            Count(super::live::FIFO) if self.name == "game/confirmation_horizon" => {
                "∞".as_bytes().to_vec()
            }
            Count(_) if self.name == "game/language" => {
                super::language_value(self.enum_name()).as_bytes().to_vec()
            }
            Count(index) if usize::from(index) < v.labels.len() => {
                self.enum_name().as_bytes().to_vec()
            }
            Integer(_) | Count(_) | Decimal(_) => {
                mode = Mode::Number;
                format_number(v.current.number(), self.multiplier, self.bounds.step).into_bytes()
            }
            Flag(enabled) => {
                mode = if enabled {
                    Mode::Enabled
                } else {
                    Mode::Disabled
                };
                Vec::new()
            }
            Text => self.text()?.to_vec(),
            Options => self.selected_option()?.to_vec(),
            TextList if v.text.len() == 1 => {
                let text = &v.text[0].bytes;
                let mut out = Vec::with_capacity(text.len() + 2);
                out.push(b'{');
                out.extend_from_slice(text);
                out.push(b'}');
                out
            }
            TextList => {
                mode = Mode::Count;
                Vec::new()
            }
            Missing => return Err(format!("Missing setting {}", self.name)),
        };
        Ok(DisplayValue { mode, bytes })
    }
}
