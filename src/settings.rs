//! Schema, system defaults and user overrides in order of precedence.
//!
//! Edit a [`types::Item`] through its typed setters, [`change`](types::Item::change)
//! or [`restore`](types::Item::restore). These also publish the settings that
//! audio and scoring read without locking the registry. Saving to disk is separate.
mod access;
mod choices;
mod control;

mod icu;
mod item;
mod labels;
mod language;

mod messages;
use language::current_language;

pub(crate) use language::icu_locale;

pub(crate) use language::{message_revision, open_desktop_catalog, set_language, turkic_case};
pub(crate) use messages::translate;
mod live;
mod pending;
mod registry;
use crate::number::{integer, number};
use crate::output::replace_file;
use crate::xml::escape;
pub use control::control;
pub use item::{blank_item, item};
pub use language::{
    language_id, language_key, language_setting, language_value, languages, select_language,
};
pub use live::{
    attenuate, difficulty, effect_volume, music_volume, normalize_songs, playlist_timeout, publish,
    round_trip, svg_lod,
};
pub use pending::{PendingSave, pending_save};

pub(crate) use registry::load_desktop;
pub(crate) use registry::{Binding, desktop_settings};
pub use registry::{Registry, registry};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;
use std::io::{self, Write};

pub mod types {
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Layer {
        Schema,
        System,
        User,
    }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Value {
        pub numeric: f64,
        pub strings: Vec<String>,
    }
    #[derive(Debug, Default)]
    pub struct Entry {
        pub name: String,
        pub kind: String,
        pub short_desc: String,
        pub long_desc: String,
        pub unit: String,
        pub multiplier: f64,
        pub minimum: f64,
        pub maximum: f64,
        pub step: f64,
        pub labels: Vec<String>,
        pub factory: Value,
        pub system: Value,
        pub current: Value,
    }
    #[derive(Debug, Default)]
    pub struct Menu {
        pub name: String,
        pub short_desc: String,
        pub long_desc: String,
        pub items: Vec<String>,
    }
    #[derive(Default)]
    pub struct DocumentData {
        pub items: Vec<Entry>,
        pub menus: Vec<Menu>,
    }
    #[derive(Debug, Default)]
    pub struct Output {
        pub name: String,
        pub kind: String,
        pub value: Value,
        pub selection: usize,
    }
    #[derive(Debug, Copy, Clone, Default, PartialEq)]
    pub(super) enum Setting {
        #[default]
        Missing,
        Flag(bool),
        Integer(i32),
        Count(u16),
        Decimal(f32),
        Text,
        TextList,
        Options,
    }
    #[derive(Debug, Copy, Clone, Default)]
    pub struct Bounds {
        pub minimum: f64,
        pub maximum: f64,
        pub step: f64,
    }
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Field {
        pub bytes: Vec<u8>,
    }
    #[derive(Clone, Debug, Default)]
    pub struct Control {
        pub text: Vec<Field>,
        pub system_text: Vec<Field>,
        pub factory_text: Vec<Field>,
        pub(super) current: Setting,
        pub(super) system: Setting,
        pub(super) factory: Setting,
        pub labels: Vec<String>,
        pub selection: u16,
    }
    #[derive(Clone, Debug, Default)]
    pub struct Item {
        pub name: String,
        pub short_desc: String,
        pub long_desc: String,
        pub unit: String,
        pub multiplier: f64,
        pub bounds: Bounds,
        pub value: Control,
        pub previous: String,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Effect {
        None,
        Restart,
        Shaders,
        Language,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum DisplayMode {
        Literal,
        Number,
        Enabled,
        Disabled,
        Count,
    }
    #[derive(Debug)]
    pub struct DisplayValue {
        pub mode: DisplayMode,
        pub bytes: Vec<u8>,
    }
    #[derive(Debug, PartialEq, Eq)]
    pub struct Language {
        pub key: String,
        pub name: String,
    }
    #[derive(Debug, PartialEq, Eq)]
    pub struct LanguageSetting {
        pub id: u16,
        pub apply: bool,
    }

    pub use super::control::Change;

    pub use super::labels::{Labels, config_labels};
}

use types::*;

#[derive(Default)]
pub struct Settings {
    items: BTreeMap<String, Entry>,
    menus: Vec<Menu>,
}

pub fn settings() -> Box<Settings> {
    Box::default()
}

fn config_file(
    paths: &crate::assets::types::SystemPaths,
    system: bool,
) -> io::Result<std::path::PathBuf> {
    let dir = if system { &paths.system } else { &paths.config };
    Ok(crate::library::native_path(&dir.bytes)?.join("config.xml"))
}

fn load_settings() -> Result<Settings, String> {
    use crate::logging::{
        record,
        types::{Level, System},
    };
    let paths = crate::assets::locations();
    let mut loader = Settings::default();
    for (file, layer) in [
        (
            crate::library::native_path(&paths.share.bytes).map(|p| p.join("config/schema.xml")),
            Layer::Schema,
        ),
        (config_file(paths, true), Layer::System),
        (config_file(paths, false), Layer::User),
    ] {
        let path = file.map_err(|e| e.to_string())?;
        if let Some(warnings) =
            crate::xml::load_layer(&path, System::CONFIG, |xml| loader.apply(xml, layer))?
        {
            for warning in warnings {
                record(System::CONFIG, Level::Warning, warning.as_bytes());
            }
        }
    }
    Ok(loader)
}

fn attr<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str, String> {
    node.attribute(key)
        .ok_or_else(|| format!("attribute {key} not found"))
}

fn text<'a>(node: Node<'a, '_>) -> &'a str {
    node.children()
        .find(Node::is_text)
        .and_then(|n| n.text())
        .unwrap_or_default()
}

fn label(node: Node<'_, '_>, key: &str) -> String {
    node.children()
        .find(|n| n.has_tag_name(key))
        .map(text)
        .unwrap_or_default()
        .into()
}

// f64 can represent all three schema numeric types exactly. Round to the
// specified storage type before carrying a value between layers.
fn parse_number(value: &str, kind: &str) -> Result<f64, String> {
    match kind {
        "int" => integer(value).map(f64::from),
        "uint" => integer(value).map(|v| f64::from(v as u16)),
        "float" => number::<f32>(value).map(f64::from),
        _ => Err(format!("Invalid numeric type {kind}")),
    }
}

impl Entry {
    fn numeric(
        &mut self,
        node: Node<'_, '_>,
        schema: bool,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        let kind = &self.kind;
        let value = attr(node, "value")?;
        if !value.is_empty() {
            match parse_number(value, kind) {
                Ok(n) => self.current.numeric = n,
                Err(_) if kind == "float" && !schema => warnings.push(format!(
                    "Ignoring invalid value='{value}' for entry={}.",
                    self.name
                )),
                Err(_) if kind == "float" => return Err(format!("Invalid float value '{value}'")),
                Err(e) => return Err(e),
            }
        }
        let limits = || node.children().filter(|n| n.has_tag_name("limits"));
        if schema && kind == "uint" {
            let mut labels = limits()
                .flat_map(|n| n.children())
                .filter(|n| n.has_tag_name("enum"))
                .peekable();
            if labels.peek().is_some() {
                self.labels = labels
                    .map(text)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect();
                self.minimum = 0.0;
                self.maximum = f64::from((self.labels.len() as u16).wrapping_sub(1));
                self.step = 1.0;
            }
        }
        if let Some(limits) = limits().next() {
            for (field, slot) in [
                ("min", &mut self.minimum),
                ("max", &mut self.maximum),
                ("step", &mut self.step),
            ] {
                if let Some(value) = limits.attribute(field) {
                    *slot = parse_number(value, kind)?;
                }
            }
        } else if schema {
            return Err("child element limits missing".into());
        }
        if let Some(ui) = node.children().find(|n| n.has_tag_name("ui")) {
            if let Some(unit) = ui.attribute("unit") {
                self.unit = unit.into();
            }
            if let Some(m) = ui.attribute("multiplier") {
                self.multiplier = parse_number(m, kind)
                    .map_err(|_| format!("attribute multiplier='{m}' value invalid"))?;
            }
        }
        Ok(())
    }

    fn update(
        &mut self,
        node: Node<'_, '_>,
        layer: Layer,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        let kind = attr(node, "type")?;
        let schema = layer == Layer::Schema;
        if schema {
            if kind.is_empty() {
                return Err("Entry type attribute is missing".into());
            }
            self.kind = kind.into();
            self.short_desc = label(node, "short");
            self.long_desc = label(node, "long");
            self.multiplier = 1.0;
            self.step = 1.0;
        } else if !kind.is_empty() && kind != self.kind && !(self.kind == "uint" && kind == "int") {
            return Err(format!(
                "Entry type mismatch: {}: schema type = {}, config type = {kind}",
                self.name, self.kind
            ));
        }
        match self.kind.as_str() {
            "bool" => {
                self.current.numeric = match attr(node, "value")? {
                    "true" => 1.0,
                    "false" => 0.0,
                    value => return Err(format!("Invalid boolean value '{value}'")),
                }
            }
            "uint" | "int" | "float" => self.numeric(node, schema, warnings)?,
            "string" => self.current.strings = vec![label(node, "stringvalue")],
            "string_list" | "option_list" => {
                let strings: Vec<_> = node
                    .children()
                    .filter(|n| n.has_tag_name("stringvalue"))
                    .map(|n| text(n).to_owned())
                    .collect();
                if self.kind == "option_list" && strings.is_empty() {
                    if schema {
                        return Err("Option list has no choices".into());
                    }
                    warnings.push(format!(
                        "Ignoring empty option list for entry={}.",
                        self.name
                    ));
                } else {
                    self.current.strings = strings;
                }
            }
            other => return Err(format!("Invalid value type in config schema: {other}")),
        }
        if schema {
            self.factory = self.current.clone();
        }
        if layer != Layer::User {
            self.system = self.current.clone();
        }
        Ok(())
    }
}

impl Settings {
    pub fn apply(&mut self, xml: &str, layer: Layer) -> Result<Vec<String>, String> {
        let doc = Document::parse_with_options(
            xml,
            ParsingOptions {
                allow_dtd: true,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let root = doc.root_element();
        let mut warnings = Vec::new();
        if !root.has_tag_name("performous") {
            return Ok(warnings);
        }
        let mut menus = Vec::new();
        for entry in root
            .children()
            .filter(|n| n.has_tag_name("menu"))
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("entry"))
        {
            menus.push(Menu {
                name: attr(entry, "name")?.into(),
                short_desc: label(entry, "short"),
                long_desc: label(entry, "long"),
                items: Vec::new(),
            });
        }
        if !menus.is_empty() {
            self.menus = menus;
        }
        for node in root.children().filter(|n| n.has_tag_name("entry")) {
            let line = doc.text_pos_at(node.range().start).row;
            let name = attr(node, "name").map_err(|e| format!("{line} element entry {e}"))?;
            if name.is_empty() {
                return Err("element Entry missing name attribute".into());
            }
            let entry = if layer == Layer::Schema {
                if self.items.contains_key(name) {
                    return Err(format!(
                        "Configuration schema contains the same value twice: {name}"
                    ));
                }
                if node.attribute("hidden") != Some("true")
                    && let Some(menu) = self.menus.iter_mut().find(|menu| {
                        name.strip_prefix(&menu.name)
                            .is_some_and(|tail| tail.starts_with('/'))
                    })
                {
                    menu.items.push(name.into());
                }
                self.items.entry(name.into()).or_insert_with(|| Entry {
                    name: name.into(),
                    ..Default::default()
                })
            } else if let Some(entry) = self.items.get_mut(name) {
                entry
            } else {
                warnings.push(format!(
                    "Ignored entry={name}; does not exist in config schema."
                ));
                continue;
            };
            entry
                .update(node, layer, &mut warnings)
                .map_err(|e| format!("{line}: Error while reading entry: {e}"))?;
        }
        Ok(warnings)
    }
    pub fn finish(&mut self) -> DocumentData {
        DocumentData {
            items: std::mem::take(&mut self.items).into_values().collect(),
            menus: std::mem::take(&mut self.menus),
        }
    }
}

pub fn step_integer(value: i32, direction: i32, step: i32, min: i32, max: i32) -> i32 {
    if step == 0 {
        return value;
    }
    let step = i64::from(step);
    let next = ((i64::from(value) + i64::from(direction) * step) / step) * step;
    if next < i64::from(min) {
        min
    } else if next > i64::from(max) {
        max
    } else {
        next as i32
    }
}

pub fn step_float(value: f32, direction: i32, step: f32, min: f32, max: f32) -> f32 {
    if step == 0.0 {
        return value;
    }
    let next = ((value + direction as f32 * step) / step).round() * step;
    if next < min {
        min
    } else if next > max {
        max
    } else {
        next
    }
}

pub fn step_option(selection: u16, direction: i32, count: usize) -> u16 {
    let count = count as u16;
    if count == 0 {
        return 0;
    }
    selection.wrapping_add(direction as u16).wrapping_add(count) % count
}

pub fn format_number(value: f64, multiplier: f64, step: f64) -> String {
    let mut s = (multiplier as f32 * step as f32).abs();
    let mut precision = 0;
    while s > 0.0 && s * 10.0 < 10.0 {
        s *= 10.0;
        precision += 1;
    }
    format!("{:.*}", precision, value * multiplier)
}

fn write_string(out: &mut impl Write, s: &str) -> io::Result<()> {
    out.write_all(b"    <stringvalue>")?;
    escape(out, s, false)?;
    writeln!(out, "</stringvalue>")
}

fn write_entries(out: &mut impl Write, entries: &[Output]) -> io::Result<()> {
    writeln!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<performous>"
    )?;
    for entry in entries {
        out.write_all(b"  <entry type=\"")?;
        escape(out, &entry.kind, true)?;
        out.write_all(b"\" name=\"")?;
        escape(out, &entry.name, true)?;
        let value = &entry.value;
        match entry.kind.as_str() {
            "bool" => writeln!(out, "\" value=\"{}\"/>", value.numeric != 0.0)?,
            "int" | "uint" => writeln!(out, "\" value=\"{}\"/>", value.numeric as i64)?,
            "float" => writeln!(out, "\" value=\"{:.6}\"/>", value.numeric)?,
            _ if value.strings.is_empty() => writeln!(out, "\"/>")?,
            _ => {
                writeln!(out, "\">")?;
                let selected = if entry.kind == "option_list" {
                    value.strings.get(entry.selection)
                } else {
                    None
                };
                if let Some(s) = selected {
                    write_string(out, s)?;
                }
                for s in &value.strings {
                    if Some(s) != selected {
                        write_string(out, s)?;
                    }
                }
                writeln!(out, "  </entry>")?;
            }
        }
    }
    writeln!(out, "</performous>")
}

pub fn save(path: &[u8], entries: &[Output]) -> io::Result<()> {
    if entries.is_empty() {
        let path = crate::library::path(path)?;
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    replace_file(&crate::library::path(path)?, |out| {
        write_entries(out, entries)
    })
}
