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
pub use item::blank_item;
pub use language::language_id;
#[cfg(test)]
use language::languages;
pub(crate) use language::{language_setting, language_value};
pub(crate) use live::{OffVocalModel, confirmation_horizon, off_vocal_model, playlist_timeout};
pub(crate) use live::{attenuate, effect_volume, round_trip, svg_lod};
pub use live::{difficulty, music_volume, normalize_songs, publish, write_replaygain_tags};
pub use pending::{PendingSave, pending_save};

pub use registry::Registry;
pub(crate) use registry::load_desktop;
pub(crate) use registry::{Binding, desktop_settings};
#[cfg(test)]
pub(crate) use registry::{install_catalog_test_settings, registry};
use roxmltree::Node;
use std::collections::BTreeMap;
use std::io::{self, Write};

pub mod types {
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Layer {
        Schema,
        System,
        User,
    }
    #[derive(Debug, Default)]
    pub struct Menu {
        pub name: String,
        pub short_desc: String,
        pub long_desc: String,
        pub items: Vec<String>,
    }
    #[derive(Debug, Default)]
    pub struct Output {
        pub name: String,
        pub value: Setting,
        pub selection: usize,
    }
    #[derive(Debug, Clone, Default, PartialEq)]
    pub enum Setting {
        #[default]
        Missing,
        Flag(bool),
        Integer(i32),
        Count(u16),
        Decimal(f32),
        Text(Field),
        TextList(Vec<Field>),
        Options(Vec<Field>),
    }
    #[derive(Debug, Copy, Clone, Default)]
    pub struct Bounds {
        pub minimum: f64,
        pub maximum: f64,
        pub step: f64,
    }
    pub use crate::assets::types::Name as Field;
    #[derive(Clone, Debug, Default)]
    pub struct Item {
        pub name: String,
        pub short_desc: String,
        pub long_desc: String,
        pub unit: String,
        pub multiplier: f64,
        pub bounds: Bounds,
        pub current: Setting,
        pub system: Setting,
        pub factory: Setting,
        pub labels: Vec<String>,
        pub selection: u16,
        pub previous: String,
    }
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub enum Effect {
        None,
        Restart,
        Shaders,
        Theme,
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

    pub use super::labels::Labels;
}

use types::*;

#[derive(Default)]
pub struct Settings {
    pub items: BTreeMap<String, Item>,
    pub menus: Vec<Menu>,
}

pub fn settings() -> Box<Settings> {
    Box::default()
}

fn config_file(paths: &crate::assets::types::SystemPaths, system: bool) -> std::path::PathBuf {
    let dir = if system { &paths.system } else { &paths.config };
    dir.join("config.xml")
}

fn load_settings() -> Result<Settings, String> {
    use crate::logging::{Level, System, record};
    let paths = crate::assets::locations();
    let mut loader = Settings::default();
    for (path, layer) in [
        (paths.share.join("config/schema.xml"), Layer::Schema),
        (config_file(paths, true), Layer::System),
        (config_file(paths, false), Layer::User),
    ] {
        if let Some(warnings) = crate::xml::load_layer(&path, System::Config, |xml| loader.apply(xml, layer))? {
            for warning in warnings {
                record(System::Config, Level::Warning, warning.as_bytes());
            }
        }
    }
    Ok(loader)
}

fn attr<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str, String> {
    node.attribute(key).ok_or_else(|| format!("attribute {key} not found"))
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

fn parse_number(value: &str, kind: &str) -> Result<Setting, String> {
    match kind {
        "int" => integer(value).map(Setting::Integer),
        "uint" => integer(value).map(|v| Setting::Count(v as u16)),
        "float" => number::<f32>(value).map(Setting::Decimal),
        _ => Err(format!("Invalid numeric type {kind}")),
    }
}

impl Item {
    fn numeric(
        &mut self,
        kind: &str,
        node: Node<'_, '_>,
        schema: bool,
        warnings: &mut Vec<String>,
    ) -> Result<(), String> {
        let value = attr(node, "value")?;
        if schema || !value.is_empty() {
            match parse_number(if value.is_empty() { "0" } else { value }, kind) {
                Ok(n) => self.current = n,
                Err(_) if kind == "float" && !schema => {
                    warnings.push(format!("Ignoring invalid value='{value}' for entry={}.", self.name))
                }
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
                self.labels = labels.map(text).filter(|s| !s.is_empty()).map(String::from).collect();
                self.bounds.minimum = 0.0;
                self.bounds.maximum = f64::from((self.labels.len() as u16).wrapping_sub(1));
                self.bounds.step = 1.0;
            }
        }
        if let Some(limits) = limits().next() {
            for (field, slot) in [
                ("min", &mut self.bounds.minimum),
                ("max", &mut self.bounds.maximum),
                ("step", &mut self.bounds.step),
            ] {
                if let Some(value) = limits.attribute(field) {
                    *slot = parse_number(value, kind)?.number();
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
                    .map_err(|_| format!("attribute multiplier='{m}' value invalid"))?
                    .number();
            }
        }
        Ok(())
    }

    fn update(&mut self, node: Node<'_, '_>, layer: Layer, warnings: &mut Vec<String>) -> Result<(), String> {
        let kind = attr(node, "type")?;
        let schema = layer == Layer::Schema;
        if schema {
            if kind.is_empty() {
                return Err("Entry type attribute is missing".into());
            }
            self.short_desc = label(node, "short");
            self.long_desc = label(node, "long");
            self.multiplier = 1.0;
            self.bounds.step = 1.0;
        } else if !kind.is_empty() && kind != self.current.kind() && !(self.current.kind() == "uint" && kind == "int") {
            return Err(format!(
                "Entry type mismatch: {}: schema type = {}, config type = {kind}",
                self.name,
                self.current.kind()
            ));
        }
        let kind = if schema { kind } else { self.current.kind() };
        match kind {
            "bool" => {
                self.current = match attr(node, "value")? {
                    "true" => Setting::Flag(true),
                    "false" => Setting::Flag(false),
                    value => return Err(format!("Invalid boolean value '{value}'")),
                }
            }
            "uint" | "int" | "float" => self.numeric(kind, node, schema, warnings)?,
            "string" => {
                self.current = Setting::Text(Field {
                    bytes: label(node, "stringvalue").into_bytes(),
                })
            }
            "string_list" | "option_list" => {
                let strings: Vec<_> = node
                    .children()
                    .filter(|n| n.has_tag_name("stringvalue"))
                    .map(|n| Field {
                        bytes: text(n).as_bytes().to_vec(),
                    })
                    .collect();
                if kind == "option_list" && strings.is_empty() {
                    if schema {
                        return Err("Option list has no choices".into());
                    }
                    warnings.push(format!("Ignoring empty option list for entry={}.", self.name));
                } else {
                    self.current = if kind == "option_list" {
                        Setting::Options(strings)
                    } else {
                        Setting::TextList(strings)
                    };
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
        let doc = crate::xml::parse(xml, u32::MAX)?;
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
                let std::collections::btree_map::Entry::Vacant(slot) = self.items.entry(name.into()) else {
                    return Err(format!("Configuration schema contains the same value twice: {name}"));
                };
                if node.attribute("hidden") != Some("true")
                    && let Some(menu) = self
                        .menus
                        .iter_mut()
                        .find(|menu| name.strip_prefix(&menu.name).is_some_and(|tail| tail.starts_with('/')))
                {
                    menu.items.push(name.into());
                }
                slot.insert(Item {
                    name: name.into(),
                    ..Default::default()
                })
            } else if let Some(entry) = self.items.get_mut(name) {
                entry
            } else {
                warnings.push(format!("Ignored entry={name}; does not exist in config schema."));
                continue;
            };
            entry
                .update(node, layer, &mut warnings)
                .map_err(|e| format!("{line}: Error while reading entry: {e}"))?;
        }
        Ok(warnings)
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

fn write_string(out: &mut impl Write, field: &Field) -> io::Result<()> {
    let s = std::str::from_utf8(&field.bytes).map_err(io::Error::other)?;
    out.write_all(b"    <stringvalue>")?;
    escape(out, s, false)?;
    writeln!(out, "</stringvalue>")
}

fn write_entries(out: &mut impl Write, entries: &[Output]) -> io::Result<()> {
    writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<performous>")?;
    for entry in entries {
        out.write_all(b"  <entry type=\"")?;
        escape(out, entry.value.kind(), true)?;
        out.write_all(b"\" name=\"")?;
        escape(out, &entry.name, true)?;
        match &entry.value {
            Setting::Flag(v) => writeln!(out, "\" value=\"{v}\"/>")?,
            Setting::Integer(v) => writeln!(out, "\" value=\"{v}\"/>")?,
            Setting::Count(v) => writeln!(out, "\" value=\"{v}\"/>")?,
            Setting::Decimal(v) => writeln!(out, "\" value=\"{v:.6}\"/>")?,
            value if value.fields().is_empty() => writeln!(out, "\"/>")?,
            value => {
                writeln!(out, "\">")?;
                let selected = match value {
                    Setting::Options(fields) => fields.get(entry.selection),
                    _ => None,
                };
                if let Some(s) = selected {
                    write_string(out, s)?;
                }
                for s in value.fields() {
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

pub fn save(path: &std::path::Path, entries: &[Output]) -> io::Result<()> {
    if entries.is_empty() {
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    replace_file(path, |out| write_entries(out, entries))
}
