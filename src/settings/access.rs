//! Typed access to a live setting. Keep writes here so that the mixer and
//! scoring threads see the same changes as the menu.
use super::types::{Change, Item, Setting};
use std::mem::discriminant;

impl Item {
    fn mismatch(&self, kind: &str) -> String {
        if self.value.current == Setting::Missing {
            format!(
                "Config item {}, requested_type={kind} used by Performous but missing from config schema",
                self.name
            )
        } else {
            format!(
                "Config item type mismatch: item={}, type={}, requested={kind}",
                self.name,
                self.value.current.kind()
            )
        }
    }

    fn require(&self, expected: Setting) -> Result<(), String> {
        if discriminant(&self.value.current) == discriminant(&expected) {
            Ok(())
        } else {
            Err(self.mismatch(expected.kind()))
        }
    }

    fn set(&mut self, value: Setting) -> Result<(), String> {
        self.require(value)?;
        self.value.current = value;
        self.publish();
        Ok(())
    }

    pub fn integer(&self) -> Result<i32, String> {
        match self.value.current {
            Setting::Integer(value) => Ok(value),
            _ => Err(self.mismatch("int")),
        }
    }

    pub fn set_integer(&mut self, value: i32) -> Result<(), String> {
        self.set(Setting::Integer(value))
    }

    pub fn count(&self) -> Result<u16, String> {
        match self.value.current {
            Setting::Count(value) => Ok(value),
            _ => Err(self.mismatch("uint")),
        }
    }

    pub fn set_count(&mut self, value: u16) -> Result<(), String> {
        self.set(Setting::Count(value))
    }

    pub fn decimal(&self) -> Result<f32, String> {
        match self.value.current {
            Setting::Decimal(value) => Ok(value),
            _ => Err(self.mismatch("float")),
        }
    }

    pub fn set_decimal(&mut self, value: f32) -> Result<(), String> {
        self.set(Setting::Decimal(value))
    }

    pub fn flag(&self) -> Result<bool, String> {
        match self.value.current {
            Setting::Flag(value) => Ok(value),
            _ => Err(self.mismatch("bool")),
        }
    }

    pub fn set_flag(&mut self, value: bool) -> Result<(), String> {
        self.set(Setting::Flag(value))
    }

    pub fn check_list(&self) -> Result<(), String> {
        self.require(Setting::TextList)
    }

    fn bytes_at(&self, index: usize) -> Result<&[u8], String> {
        self.value
            .text
            .get(index)
            .map(|field| field.bytes.as_slice())
            .ok_or_else(|| format!("Missing value {index} for setting {}", self.name))
    }

    pub fn text(&self) -> Result<&[u8], String> {
        self.require(Setting::Text)?;
        self.bytes_at(0)
    }

    pub fn selected_option(&self) -> Result<&[u8], String> {
        self.require(Setting::Options)?;
        self.bytes_at(usize::from(self.value.selection))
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
