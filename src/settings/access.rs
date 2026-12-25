//! Typed access to a live setting. Keep writes here so that the mixer and
//! scoring threads see the same changes as the menu.
use super::types::{Change, Field, Item, Setting};

impl Item {
    fn mismatch(&self, kind: &str) -> String {
        if self.current == Setting::Missing {
            format!(
                "Config item {}, requested_type={kind} used by Performous but missing from config schema",
                self.name
            )
        } else {
            format!(
                "Config item type mismatch: item={}, type={}, requested={kind}",
                self.name,
                self.current.kind()
            )
        }
    }

    fn set(&mut self, value: Setting) -> Result<(), String> {
        if std::mem::discriminant(&self.current) != std::mem::discriminant(&value) {
            return Err(self.mismatch(value.kind()));
        }
        self.current = value;
        self.publish();
        Ok(())
    }

    pub fn integer(&self) -> Result<i32, String> {
        match self.current {
            Setting::Integer(value) => Ok(value),
            _ => Err(self.mismatch("int")),
        }
    }

    pub fn set_integer(&mut self, value: i32) -> Result<(), String> {
        self.set(Setting::Integer(value))
    }

    pub fn count(&self) -> Result<u16, String> {
        match self.current {
            Setting::Count(value) => Ok(value),
            _ => Err(self.mismatch("uint")),
        }
    }

    pub fn set_count(&mut self, value: u16) -> Result<(), String> {
        self.set(Setting::Count(value))
    }

    pub fn decimal(&self) -> Result<f32, String> {
        match self.current {
            Setting::Decimal(value) => Ok(value),
            _ => Err(self.mismatch("float")),
        }
    }

    pub fn set_decimal(&mut self, value: f32) -> Result<(), String> {
        self.set(Setting::Decimal(value))
    }

    pub fn flag(&self) -> Result<bool, String> {
        match self.current {
            Setting::Flag(value) => Ok(value),
            _ => Err(self.mismatch("bool")),
        }
    }

    pub fn set_flag(&mut self, value: bool) -> Result<(), String> {
        self.set(Setting::Flag(value))
    }

    pub fn list(&self) -> Result<&[Field], String> {
        match &self.current {
            Setting::TextList(fields) => Ok(fields),
            _ => Err(self.mismatch("string_list")),
        }
    }

    pub fn list_mut(&mut self) -> Result<&mut Vec<Field>, String> {
        match self.current {
            Setting::TextList(ref mut fields) => Ok(fields),
            _ => Err(self.mismatch("string_list")),
        }
    }

    pub fn text(&self) -> Result<&[u8], String> {
        match &self.current {
            Setting::Text(field) => Ok(&field.bytes),
            _ => Err(self.mismatch("string")),
        }
    }

    pub fn selected_option(&self) -> Result<&[u8], String> {
        let Setting::Options(fields) = &self.current else {
            return Err(self.mismatch("option_list"));
        };
        fields
            .get(usize::from(self.selection))
            .map(|field| field.bytes.as_slice())
            .ok_or_else(|| format!("Missing value {} for setting {}", self.selection, self.name))
    }

    pub fn apply(&mut self, change: Change) -> Result<(), String> {
        match change {
            Change::Toggle => self.set_flag(!self.flag()?),
            Change::Cycle(last) => {
                let current = self.count()?;
                self.set_count(if current >= last { 0 } else { current + 1 })
            }
            Change::Increase | Change::Decrease => {
                self.decimal()?;
                self.change(if change == Change::Increase { 1 } else { -1 });
                Ok(())
            }
        }
    }
}
