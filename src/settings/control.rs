//! Convert schema values once. Text stays in native bytes until an XML save.
use super::{step_float, step_integer, step_option, types::*};

impl Setting {
    fn from_schema(kind: &str, value: f64) -> Self {
        match kind {
            "bool" => Self::Flag(value != 0.),
            "int" => Self::Integer(value as i32),
            "uint" => Self::Count(value as u16),
            "float" => Self::Decimal(value as f32),
            "string" => Self::Text,
            "string_list" => Self::TextList,
            "option_list" => Self::Options,
            _ => Self::Missing,
        }
    }

    pub(super) fn kind(self) -> &'static str {
        match self {
            Self::Flag(_) => "bool",
            Self::Integer(_) => "int",
            Self::Count(_) => "uint",
            Self::Decimal(_) => "float",
            Self::Text => "string",
            Self::TextList => "string_list",
            Self::Options => "option_list",
            Self::Missing => "",
        }
    }

    pub(super) fn number(self) -> f64 {
        match self {
            Self::Flag(value) => f64::from(value),
            Self::Integer(value) => f64::from(value),
            Self::Count(value) => f64::from(value),
            Self::Decimal(value) => f64::from(value),
            _ => 0.,
        }
    }
}

pub fn control(entry: &mut Entry) -> Control {
    fn take_fields(value: &mut Value) -> Vec<Field> {
        std::mem::take(&mut value.strings)
            .into_iter()
            .map(|s| Field {
                bytes: s.into_bytes(),
            })
            .collect()
    }
    Control {
        text: take_fields(&mut entry.current),
        system_text: take_fields(&mut entry.system),
        factory_text: take_fields(&mut entry.factory),
        current: Setting::from_schema(&entry.kind, entry.current.numeric),
        system: Setting::from_schema(&entry.kind, entry.system.numeric),
        factory: Setting::from_schema(&entry.kind, entry.factory.numeric),
        labels: std::mem::take(&mut entry.labels),
        selection: 0,
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Change {
    Increase,
    Decrease,
    Toggle,
    Cycle(u16),
}

impl Control {
    pub(super) fn advance(&mut self, direction: i32, bounds: Bounds) {
        use Setting::*;
        let Bounds {
            minimum,
            maximum,
            step,
        } = bounds;
        match &mut self.current {
            Flag(value) => *value = !*value,
            Integer(value) => {
                *value = step_integer(
                    *value,
                    direction,
                    step as i32,
                    minimum as i32,
                    maximum as i32,
                );
            }
            Count(value) => {
                *value = step_integer(
                    i32::from(*value),
                    direction,
                    step as i32,
                    minimum as i32,
                    maximum as i32,
                ) as u16;
            }
            Decimal(value) => {
                *value = step_float(
                    *value,
                    direction,
                    step as f32,
                    minimum as f32,
                    maximum as f32,
                );
            }
            Options => self.selection = step_option(self.selection, direction, self.text.len()),
            Text | TextList | Missing => {}
        }
    }

    pub fn is_default(&self, factory: bool) -> bool {
        if factory {
            self.current == self.factory && self.text == self.factory_text
        } else {
            self.current == self.system && self.text == self.system_text
        }
    }

    pub(super) fn reset(&mut self, factory: bool) {
        let (value, fields) = if factory {
            (self.factory, &self.factory_text)
        } else {
            (self.system, &self.system_text)
        };
        self.current = value;
        self.text.clone_from(fields);
    }

    pub fn make_system(&mut self) {
        self.system = self.current;
        self.system_text.clone_from(&self.text);
    }

    pub fn contains(&self, bytes: &[u8]) -> bool {
        self.text.iter().any(|field| field.bytes == bytes)
    }

    pub fn append(&mut self, bytes: &[u8]) {
        self.text.push(Field {
            bytes: bytes.to_owned(),
        });
    }

    pub fn stored_value(&self, name: &str) -> Result<Output, std::str::Utf8Error> {
        let strings = self
            .text
            .iter()
            .map(|field| std::str::from_utf8(&field.bytes).map(str::to_owned))
            .collect::<Result<_, _>>()?;
        Ok(Output {
            name: name.into(),
            kind: self.current.kind().into(),
            value: Value {
                numeric: self.current.number(),
                strings,
            },
            selection: usize::from(self.selection),
        })
    }

    pub(crate) fn add_label(&mut self, label: &str) -> u16 {
        if !self.labels.iter().any(|name| name == label) {
            self.labels.push(label.to_owned());
        }
        (self.labels.len() - 1) as u16
    }

    pub fn select_option(&mut self, index: u16) {
        // The native unsigned upper bound is 65535 on an empty list.
        self.selection = index.min(self.text.len().wrapping_sub(1) as u16);
    }
}
