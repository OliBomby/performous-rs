use super::*;
use crate::number::{number, numeric_prefix};
use roxmltree::Node;

impl Profile {
    pub fn matches(&self, source: Source) -> bool {
        source.kind == self.source
            && (self.device_min..=self.device_max).contains(&source.device)
            && (self.channel_min..=self.channel_max).contains(&source.channel)
    }
}

fn error(node: Node<'_, '_>, message: &str) -> String {
    let line = node.document().text_pos_at(node.range().start).row;
    format!("{line} element {} {message}", node.tag_name().name())
}

fn attribute<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str, String> {
    node.attribute(key)
        .ok_or_else(|| error(node, &format!("attribute {key} not found")))
}

fn unsigned(node: Node<'_, '_>, key: &str, default: Option<u32>) -> Result<u32, String> {
    let Some(value) = node.attribute(key) else {
        return default.ok_or_else(|| error(node, "Mandatory attribute hw is missing or invalid"));
    };
    numeric_prefix(value, false)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| error(node, &format!("attribute {key} value invalid: {value}")))
}

fn unique<'a, 'b>(mut nodes: impl Iterator<Item = Node<'a, 'b>>) -> Option<Node<'a, 'b>> {
    let first = nodes.next()?;
    nodes.next().is_none().then_some(first)
}

fn button(device: DevType, name: &str, warnings: &mut Vec<String>) -> u32 {
    if name.is_empty() {
        return GENERIC_UNASSIGNED;
    }
    let name = name.to_uppercase().replace('-', "_");
    for kind in [device, DevType::GENERIC] {
        if let Some(id) = buttons::button_id(kind, &name) {
            return id;
        }
    }
    warnings.push(format!("Unknown button name={name} in controllers.xml."));
    GENERIC_UNASSIGNED
}

fn mappings(
    node: Node<'_, '_>,
    device: DevType,
    warnings: &mut Vec<String>,
) -> Result<Vec<Mapping>, String> {
    let mut result = BTreeMap::new();
    for group in node.children().filter(|n| n.has_tag_name("mapping")) {
        for entry in group.children().filter(Node::is_element) {
            let offset = match entry.tag_name().name() {
                "axis" => AXIS,
                "hat" => HAT,
                _ => 0,
            };
            let hw = unsigned(entry, "hw", None)?.wrapping_add(offset);
            // Dispatch the positive half-axis before the negative half, as
            // both can map to the same button in a custom profile.
            let buttons = ["map", "positive", "negative", "up", "down", "left", "right"]
                .map(|name| button(device, entry.attribute(name).unwrap_or_default(), warnings));
            result.insert(hw, Mapping { hw, buttons });
        }
    }
    Ok(result.into_values().collect())
}

pub fn parse_profiles(text: &str) -> Result<Profiles, String> {
    let document = crate::xml::parse(text, 100_000)?;
    let root = document.root_element();
    let mut profiles = Profiles::default();
    if !root.has_tag_name("controllers") {
        return Ok(profiles);
    }
    for (section, source) in [
        ("joystick", SourceType::JOYSTICK),
        ("midi", SourceType::MIDI),
    ] {
        for node in root
            .children()
            .filter(|n| n.has_tag_name(section))
            .flat_map(|group| group.children())
            .filter(|n| n.has_tag_name("controller"))
        {
            let name = attribute(node, "name")?.to_owned();
            let device = match attribute(node, "type")? {
                "guitar" => DevType::GUITAR,
                "drumkit" => DevType::DRUMS,
                "keytar" => DevType::KEYTAR,
                "piano" => DevType::PIANO,
                "dancepad" => DevType::DANCEPAD,
                other => {
                    profiles.warnings.push(format!(
                        "Skipping controller in controllers.xml Unknown controller type={other}"
                    ));
                    continue;
                }
            };
            let description = unique(
                node.children()
                    .filter(|n| n.has_tag_name("description"))
                    .flat_map(|n| n.children())
                    .filter(Node::is_text),
            )
            .and_then(|n| n.text())
            .unwrap_or_default()
            .into();
            let mut profile = Profile {
                name,
                description,
                source,
                device,
                pattern: String::new(),
                has_regex: false,
                latency: 0.0,
                device_min: 0,
                device_max: u32::MAX,
                channel_min: 0,
                channel_max: u32::MAX,
                mappings: mappings(node, device, &mut profiles.warnings)?,
            };
            if let Some(filter) = unique(node.children().filter(|n| n.has_tag_name("device"))) {
                if let Some(pattern) = filter.attribute("regex") {
                    profile.has_regex = true;
                    profile.pattern = pattern.to_owned();
                }
                profile.device_min = unsigned(filter, "min", Some(0))?;
                profile.device_max = unsigned(filter, "max", Some(u32::MAX))?;
                if let Some(value) = filter.attribute("latency") {
                    profile.latency = number(value).map_err(|_| {
                        error(filter, &format!("attribute latency value invalid: {value}"))
                    })?;
                }
            }
            if let Some(channel) = unique(node.children().filter(|n| n.has_tag_name("channel"))) {
                profile.channel_min = unsigned(channel, "min", Some(0))?;
                profile.channel_max = unsigned(channel, "max", Some(u32::MAX))?;
            }
            profiles.definitions.push(profile);
        }
    }
    Ok(profiles)
}
