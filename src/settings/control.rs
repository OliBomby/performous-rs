//! Live controls keep numeric widths and raw native text. The UI can borrow
//! the active slot directly, while mixer and loader threads read snapshots.
use super::{publish, step_float, step_integer, step_option, types::*};

pub fn scalar(kind: &str, value: f64) -> Scalar {
    let mut slot = Scalar::default();
    match kind {
        "bool" => slot.flag = value != 0.0,
        "int" => slot.integer = value as i32,
        "uint" => slot.count = value as u16,
        "float" => slot.decimal = value as f32,
        _ => {}
    }
    slot
}

impl Scalar {
    pub fn number(&self, kind: &str) -> f64 {
        match kind {
            "bool" => f64::from(self.flag),
            "int" => f64::from(self.integer),
            "uint" => f64::from(self.count),
            "float" => f64::from(self.decimal),
            _ => 0.0,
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
        current: scalar(&entry.kind, entry.current.numeric),
        system: scalar(&entry.kind, entry.system.numeric),
        factory: scalar(&entry.kind, entry.factory.numeric),
        labels: std::mem::take(&mut entry.labels),
        selection: 0,
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Change {
    Unchanged,
    Increase,
    Decrease,
    Toggle,
    Cycle(u16),
}

#[derive(Debug, Copy, Clone)]
pub struct Edit {
    pub name: &'static str,
    pub change: Change,
}

impl Edit {
    pub fn kind(&self) -> &'static str {
        match self.change {
            Change::Toggle => "bool",
            Change::Cycle(_) => "uint",
            Change::Increase | Change::Decrease => "float",
            Change::Unchanged => "",
        }
    }
}

impl Control {
    pub fn adjust(&mut self, edit: &Edit, bounds: Bounds) {
        match edit.change {
            Change::Increase => self.advance("float", 1, bounds),
            Change::Decrease => self.advance("float", -1, bounds),
            Change::Toggle => self.current.flag = !self.current.flag,
            Change::Cycle(last) => {
                self.current.count = if self.current.count >= last {
                    0
                } else {
                    self.current.count + 1
                };
            }
            Change::Unchanged => {}
        }
    }

    pub fn notify(&self, name: &str, kind: &str) {
        if !name.is_empty() && matches!(kind, "uint" | "float" | "bool") {
            publish(name, self.current.number(kind));
        }
    }

    pub fn advance(&mut self, kind: &str, direction: i32, bounds: Bounds) {
        let Bounds {
            minimum,
            maximum,
            step,
        } = bounds;
        let v = &mut self.current;
        match kind {
            "bool" => v.flag = !v.flag,
            "int" => {
                v.integer = step_integer(
                    v.integer,
                    direction,
                    step as i32,
                    minimum as i32,
                    maximum as i32,
                )
            }
            "uint" => {
                v.count = step_integer(
                    i32::from(v.count),
                    direction,
                    step as i32,
                    minimum as i32,
                    maximum as i32,
                ) as u16
            }
            "float" => {
                v.decimal = step_float(
                    v.decimal,
                    direction,
                    step as f32,
                    minimum as f32,
                    maximum as f32,
                )
            }
            "option_list" => {
                self.selection = step_option(self.selection, direction, self.text.len())
            }
            _ => {}
        }
    }

    pub fn is_default(&self, factory: bool) -> bool {
        if factory {
            self.current == self.factory && self.text == self.factory_text
        } else {
            self.current == self.system && self.text == self.system_text
        }
    }

    pub fn reset(&mut self, factory: bool) {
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

    pub fn stored_value(&self, name: &str, kind: &str) -> Result<Output, std::str::Utf8Error> {
        let strings = self
            .text
            .iter()
            .map(|field| std::str::from_utf8(&field.bytes).map(str::to_owned))
            .collect::<Result<_, _>>()?;
        Ok(Output {
            name: name.into(),
            kind: kind.into(),
            value: Value {
                numeric: self.current.number(kind),
                strings,
            },
            selection: usize::from(self.selection),
        })
    }

    pub fn add_label(&mut self, label: &str) -> u16 {
        if !self.labels.iter().any(|name| name == label) {
            self.labels.push(label.to_owned());
        }
        (self.labels.len() - 1) as u16
    }

    pub fn select_label(&mut self, label: &str) -> bool {
        let Some(index) = self.labels.iter().position(|name| name == label) else {
            return false;
        };
        self.current.count = index as u16;
        true
    }

    pub fn select_option(&mut self, index: u16) {
        // The native unsigned upper bound is 65535 on an empty list.
        self.selection = index.min(self.text.len().wrapping_sub(1) as u16);
    }
}
