//! Schema checks for the live controls shared with native screen adapters.
//! Filenames and option values preserve their original byte encoding.
use super::types::{Edit, Item};

impl Item {
    pub(super) fn require(&self, kind: &str) -> Result<(), String> {
        if self.kind == kind {
            Ok(())
        } else if self.kind.is_empty() {
            Err(format!(
                "Config item {}, requested_type={kind} used by Performous but missing from config schema",
                self.name
            ))
        } else {
            Err(format!(
                "Config item type mismatch: item={}, type={}, requested={kind}",
                self.name, self.kind
            ))
        }
    }

    pub fn integer(&self) -> Result<i32, String> {
        self.require("int")?;
        Ok(self.value.current.integer)
    }

    pub fn count(&self) -> Result<u16, String> {
        self.require("uint")?;
        Ok(self.value.current.count)
    }

    pub fn decimal(&self) -> Result<f32, String> {
        self.require("float")?;
        Ok(self.value.current.decimal)
    }

    pub fn flag(&self) -> Result<bool, String> {
        self.require("bool")?;
        Ok(self.value.current.flag)
    }

    pub fn set_integer(&mut self, value: i32) -> Result<(), String> {
        self.require("int")?;
        self.value.current.integer = value;
        Ok(())
    }

    pub fn set_flag(&mut self, value: bool) -> Result<(), String> {
        self.require("bool")?;
        self.value.current.flag = value;
        Ok(())
    }

    pub fn set_count(&mut self, value: u16) -> Result<(), String> {
        self.require("uint")?;
        self.value.current.count = value;
        Ok(())
    }

    pub fn check_list(&self) -> Result<(), String> {
        self.require("string_list")
    }

    fn bytes_at(&self, index: usize) -> Result<&[u8], String> {
        self.value
            .text
            .get(index)
            .map(|field| field.bytes.as_slice())
            .ok_or_else(|| "rust::Vec index out of bounds".to_owned())
    }

    pub fn text(&self) -> Result<&[u8], String> {
        self.require("string")?;
        self.bytes_at(0)
    }

    pub fn selected_option(&self) -> Result<&[u8], String> {
        self.require("option_list")?;
        self.bytes_at(usize::from(self.value.selection))
    }

    pub fn apply(&mut self, edit: &Edit) -> Result<(), String> {
        self.require(edit.kind())?;
        self.edit(edit);
        Ok(())
    }
}
