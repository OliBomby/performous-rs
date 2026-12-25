//! Convert schema values once. Text stays in native bytes until an XML save.
use super::{step_float, step_integer, step_option, types::*};

impl Setting {
    pub fn fields(&self) -> &[Field] {
        match self {
            Self::Text(field) => std::slice::from_ref(field),
            Self::TextList(fields) | Self::Options(fields) => fields,
            _ => &[],
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Flag(_) => "bool",
            Self::Integer(_) => "int",
            Self::Count(_) => "uint",
            Self::Decimal(_) => "float",
            Self::Text(_) => "string",
            Self::TextList(_) => "string_list",
            Self::Options(_) => "option_list",
            Self::Missing => "",
        }
    }

    pub fn number(&self) -> f64 {
        match self {
            Self::Flag(value) => f64::from(*value),
            Self::Integer(value) => f64::from(*value),
            Self::Count(value) => f64::from(*value),
            Self::Decimal(value) => f64::from(*value),
            _ => 0.,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Change {
    Increase,
    Decrease,
    Toggle,
    Cycle(u16),
}

impl Item {
    pub fn change(&mut self, direction: i32) {
        use Setting::*;
        let Bounds { minimum, maximum, step } = self.bounds;
        match &mut self.current {
            Flag(value) => *value = !*value,
            Integer(value) => {
                *value = step_integer(*value, direction, step as i32, minimum as i32, maximum as i32);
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
                *value = step_float(*value, direction, step as f32, minimum as f32, maximum as f32);
            }
            Options(fields) => self.selection = step_option(self.selection, direction, fields.len()),
            Text(_) | TextList(_) | Missing => {}
        }
        self.publish();
    }

    pub fn is_default(&self, factory: bool) -> bool {
        &self.current == if factory { &self.factory } else { &self.system }
    }

    pub fn restore(&mut self, factory: bool) {
        self.current
            .clone_from(if factory { &self.factory } else { &self.system });
        self.publish();
    }

    pub fn make_system(&mut self) {
        self.system.clone_from(&self.current);
    }

    pub fn stored_value(&self, name: &str) -> Result<Output, std::str::Utf8Error> {
        // Fail before side effects of later settings are started.
        for field in self.current.fields() {
            std::str::from_utf8(&field.bytes)?;
        }
        Ok(Output {
            name: name.into(),
            value: self.current.clone(),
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
        self.selection = index.min(self.current.fields().len().wrapping_sub(1) as u16);
    }
}
