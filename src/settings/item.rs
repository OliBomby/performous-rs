//! Schema metadata and live controls stay together after importing the layers.
//! Only the UI translates units, toggles and counts. Text values may contain
//! native filenames that are not UTF-8.
use super::{format_number, publish, types::*};

pub fn blank_item(kind: &str) -> Item {
    let current = match kind {
        "bool" => Setting::Flag(false),
        "int" => Setting::Integer(0),
        "uint" => Setting::Count(0),
        "float" => Setting::Decimal(0.),
        "string" => Setting::Text(Field::default()),
        "string_list" => Setting::TextList(Vec::new()),
        "option_list" => Setting::Options(Vec::new()),
        _ => Setting::Missing,
    };
    Item {
        system: current.clone(),
        factory: current.clone(),
        current,
        bounds: Bounds {
            step: 1.,
            ..Default::default()
        },
        multiplier: 1.,
        ..Default::default()
    }
}

impl Item {
    pub(super) fn publish(&self) {
        if matches!(self.current, Setting::Flag(_) | Setting::Count(_) | Setting::Decimal(_)) {
            publish(&self.name, self.current.number());
        }
    }

    pub fn at_default(&self, factory: bool) -> Result<bool, String> {
        match self.current {
            Setting::Options(_) => Ok(false),
            Setting::Missing => Err(format!("Missing setting {}", self.name)),
            _ => Ok(self.is_default(factory)),
        }
    }

    pub fn adjustable(&self) -> bool {
        !matches!(&self.current, Setting::Options(fields) if fields.len() <= 1)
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
            maximum: f64::from(self.add_label(label)),
            step: 1.,
        };
    }

    pub fn enum_name(&self) -> &str {
        let Setting::Count(index) = self.current else {
            return "";
        };
        self.labels.get(usize::from(index)).map_or("", String::as_str)
    }

    pub fn display(&self) -> Result<DisplayValue, String> {
        use DisplayMode as Mode;
        use Setting::*;
        let mut mode = Mode::Literal;
        let bytes = match self.current {
            Count(super::live::FIFO) if self.name == "game/confirmation_horizon" => "∞".as_bytes().to_vec(),
            Count(_) if self.name == "game/language" => super::language_value(self.enum_name()).as_bytes().to_vec(),
            Count(index) if usize::from(index) < self.labels.len() => self.enum_name().as_bytes().to_vec(),
            Integer(_) | Count(_) | Decimal(_) => {
                mode = Mode::Number;
                format_number(self.current.number(), self.multiplier, self.bounds.step).into_bytes()
            }
            Flag(enabled) => {
                mode = if enabled { Mode::Enabled } else { Mode::Disabled };
                Vec::new()
            }
            Text(_) => self.text()?.to_vec(),
            Options(_) => self.selected_option()?.to_vec(),
            TextList(ref fields) if fields.len() == 1 => {
                let text = &fields[0].bytes;
                let mut out = Vec::with_capacity(text.len() + 2);
                out.push(b'{');
                out.extend_from_slice(text);
                out.push(b'}');
                out
            }
            TextList(_) => {
                mode = Mode::Count;
                Vec::new()
            }
            Missing => return Err(format!("Missing setting {}", self.name)),
        };
        Ok(DisplayValue { mode, bytes })
    }
}
