//! Schema, system defaults and user overrides in order of precedence.
mod access;
mod choices;
mod control;
mod item;
mod labels;
mod language;
use language::{current_language, open_catalog};
pub(crate) use language::{open_desktop_catalog, set_language};
mod live;
mod pending;
mod registry;
use crate::number::{integer, number};
use crate::output::replace_file;
use crate::xml::escape;
pub use control::{control, scalar};
pub use item::{blank_item, item};
pub use language::{
    language_id, language_key, language_setting, language_value, languages, select_language,
};
pub use live::{
    attenuate, difficulty, effect_volume, music_volume, normalize_songs, playlist_timeout, publish,
    round_trip, svg_lod,
};
pub use pending::{PendingSave, pending_save};
pub(crate) use registry::{Binding, desktop_settings, load_desktop};
pub use registry::{Registry, registry};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;
use std::io::{self, Write};

pub mod ffi {
    pub use super::control::{Change, Edit};
    pub use super::native::*;
}

#[allow(unsafe_code)]
#[cxx::bridge(namespace = "settings")]
mod native {
    #[derive(Debug, PartialEq, Eq)]
    enum Layer {
        Schema,
        System,
        User,
    }
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Value {
        numeric: f64,
        strings: Vec<String>,
    }
    #[derive(Debug, Default)]
    struct Entry {
        name: String,
        kind: String,
        short_desc: String,
        long_desc: String,
        unit: String,
        multiplier: f64,
        minimum: f64,
        maximum: f64,
        step: f64,
        labels: Vec<String>,
        factory: Value,
        system: Value,
        current: Value,
    }
    #[derive(Debug, Default)]
    struct Menu {
        name: String,
        short_desc: String,
        long_desc: String,
        items: Vec<String>,
    }
    #[derive(Default)]
    struct DocumentData {
        items: Vec<Entry>,
        menus: Vec<Menu>,
    }
    #[derive(Debug, Default)]
    struct Output {
        name: String,
        kind: String,
        value: Value,
        selection: usize,
    }
    #[derive(Debug, Copy, Clone, Default, PartialEq)]
    struct Scalar {
        flag: bool,
        integer: i32,
        count: u16,
        decimal: f32,
    }
    #[derive(Debug, Copy, Clone, Default)]
    struct Bounds {
        minimum: f64,
        maximum: f64,
        step: f64,
    }
    // Native paths and device rules may contain bytes outside UTF-8.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    struct Field {
        bytes: Vec<u8>,
    }
    #[derive(Clone, Debug, Default)]
    struct Control {
        text: Vec<Field>,
        system_text: Vec<Field>,
        factory_text: Vec<Field>,
        current: Scalar,
        system: Scalar,
        factory: Scalar,
        labels: Vec<String>,
        selection: u16,
    }
    #[derive(Clone, Debug, Default)]
    struct Item {
        name: String,
        kind: String,
        short_desc: String,
        long_desc: String,
        unit: String,
        multiplier: f64,
        bounds: Bounds,
        value: Control,
        previous: String,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum Effect {
        None,
        Restart,
        Shaders,
        Language,
    }
    #[derive(Debug, PartialEq, Eq)]
    enum DisplayMode {
        Literal,
        Number,
        Enabled,
        Disabled,
        Count,
    }
    #[derive(Debug)]
    struct DisplayValue {
        mode: DisplayMode,
        bytes: Vec<u8>,
    }
    #[derive(Debug, PartialEq, Eq)]
    struct Language {
        key: String,
        name: String,
    }
    #[derive(Debug, PartialEq, Eq)]
    struct LanguageSetting {
        id: u16,
        apply: bool,
    }

    extern "C++" {
        include!("encodinghost.hh");
        #[namespace = "encoding"]
        type Codecs = crate::encoding::ffi::Codecs;
    }
    // SAFETY: The adapter copies translations without retaining the key.
    // The device catalog outlives the labels that expose it.
    unsafe extern "C++" {
        include!("settingshost.hh");
        type Labels;
        #[cfg(feature = "webserver")]
        #[namespace = ""]
        #[cxx_name = "configLabels"]
        fn config_labels() -> Result<&'static Labels>;
        fn translate(self: &Labels, key: &[u8]) -> Result<Vec<u8>>;
        fn extended_count(self: &Labels, pattern: &str, count: usize) -> Result<String>;
        fn audio_apis(self: &Labels) -> Result<&Discovery>;
    }
    // SAFETY: the desktop owns the locale generator and ICU handles.
    // These calls copy strings and never keep references to settings.
    unsafe extern "C++" {
        type LocaleHost;
        #[namespace = "i18n"]
        fn catalog() -> Result<UniquePtr<LocaleHost>>;
        #[cfg(windows)]
        #[namespace = "i18n"]
        fn catalog_root() -> Result<UniquePtr<CxxString>>;
        fn add_path(self: Pin<&mut LocaleHost>, path: &[u8]) -> Result<()>;
        fn start_catalog(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn preload(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn system_locale(self: &LocaleHost) -> Result<String>;
        fn select_locale(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn standard_order(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn search_order(self: Pin<&mut LocaleHost>) -> Result<()>;
        fn install_messages(self: Pin<&mut LocaleHost>, key: &str) -> Result<()>;
        fn publish_collators(self: Pin<&mut LocaleHost>) -> Result<()>;
    }

    impl UniquePtr<LocaleHost> {}

    extern "C++" {
        include!("streamhost.hh");
        #[namespace = "devices"]
        type Discovery = crate::devices::ffi::Discovery;
    }

    extern "Rust" {
        fn publish(name: &str, value: f64);
        fn music_volume(preview: bool) -> u32;
        fn effect_volume() -> u32;
        fn round_trip() -> f32;
        fn difficulty() -> u32;
        fn normalize_songs() -> bool;
        fn svg_lod() -> f32;

        #[derive(ExternType)]
        type Registry;
        fn desktop_settings() -> &'static Registry;
        #[cfg(feature = "native-tests")]
        fn registry() -> Box<Registry>;
        fn menus(self: &Registry) -> &[Menu];
        #[cfg(feature = "native-tests")]
        fn setup_item(self: &mut Registry, name: String) -> &mut Item;
        fn snapshot(self: &Registry, name: &str) -> Item;
        fn blank_item(kind: &str) -> Item;
        fn change(self: &mut Item, direction: i32);
        #[cxx_name = "i"]
        fn integer(self: &Item) -> Result<i32>;
        #[cxx_name = "ui"]
        fn count(self: &Item) -> Result<u16>;
        #[cxx_name = "f"]
        fn decimal(self: &Item) -> Result<f32>;
        #[cxx_name = "b"]
        fn flag(self: &Item) -> Result<bool>;
        fn set_integer(self: &mut Item, value: i32) -> Result<()>;
        fn set_count(self: &mut Item, value: u16) -> Result<()>;
        fn set_flag(self: &mut Item, value: bool) -> Result<()>;
        fn check_list(self: &Item) -> Result<()>;
        fn text(self: &Item) -> Result<&[u8]>;
        fn selected_option(self: &Item) -> Result<&[u8]>;
        fn restore(self: &mut Item, factory: bool);
        fn at_default(self: &Item, factory: bool) -> Result<bool>;
        fn adjustable(self: &Item) -> bool;
        fn enum_name(self: &Item) -> &str;
        fn contains(self: &Control, bytes: &[u8]) -> bool;
        fn append(self: &mut Control, bytes: &[u8]);
        fn open_catalog(
            host: Pin<&mut LocaleHost>,
            setting: &mut Item,
            has_root: bool,
            root: &[u8],
            locale: &[u8],
        ) -> Result<()>;
        fn set_language(host: Pin<&mut LocaleHost>, value: &str, from_settings: bool)
        -> Result<()>;
        fn current_language() -> String;
    }
}

use ffi::*;

#[derive(Default)]
pub struct Settings {
    items: BTreeMap<String, Entry>,
    menus: Vec<Menu>,
}

pub fn settings() -> Box<Settings> {
    Box::default()
}

fn config_file(
    paths: &crate::assets::ffi::SystemPaths,
    system: bool,
) -> io::Result<std::path::PathBuf> {
    let dir = if system { &paths.system } else { &paths.config };
    Ok(crate::library::native_path(&dir.bytes)?.join("config.xml"))
}

fn load_settings(codecs: &Codecs) -> Result<Settings, String> {
    use crate::logging::{
        ffi::{Level, System},
        record,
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
            codecs.load_layer(&path, System::CONFIG, |xml| loader.apply(xml, layer))?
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
