//! PortAudio device assignment, verification and layout. The order of the
//! microphone names is supplied by the platform's existing color registry.
mod art;
mod backends;
mod panel;

mod portaudio;

pub use art::DeviceScreen;
pub(crate) use art::device_screen;
pub(crate) use backends::discover_report;
use backends::{detect, discover_names};

mod startup;

mod stream;
use crate::input::types::NavButton;

pub(crate) use startup::open_audio;
pub use startup::{Callback, Session};
use types::{Action, Channel, Device, Grid, Route};

// Only the discovery results and opened streams cross the hardware
// boundary. The routing plan and settings screen stay with the game.
pub mod types {
    #[derive(Default, Debug)]
    pub struct Device {
        pub id: i32,
        pub index: i32,
        pub name: String,
        pub flex: String,
        pub inputs: i32,
        pub outputs: i32,
    }
    #[derive(Default, Debug)]
    pub struct DeviceInfo<'a> {
        pub index: i32,
        pub name: &'a [u8],
        pub inputs: i32,
        pub outputs: i32,
    }
    #[derive(Default, Debug)]
    pub struct Api<'a> {
        pub kind: i32,
        pub name: &'a [u8],
        pub count: i32,
        pub available: bool,
    }

    pub struct Lookup {
        pub index: i32,
        pub missing: bool,
    }
    #[derive(Debug)]
    pub struct Route {
        pub index: i32,
        pub name: String,
    }

    pub struct StreamSpec {
        pub index: i32,
        pub inputs: i32,
        pub outputs: i32,
        pub rate: u32,
        pub latency: f32,
        pub flags: u32,
    }

    pub struct StreamClose<'a> {
        pub id: usize,
        pub code: i32,
        pub message: &'a [u8],
    }

    pub use super::portaudio::Discovery;

    pub(crate) use crate::settings::types::Field;
    pub(crate) use crate::{input::types::NavButton, textures::types::Layout};

    #[derive(Debug, PartialEq, Eq)]
    pub enum Action {
        Idle,
        Save,
        Cancel,
        Pause,
    }
    #[derive(Debug)]
    pub struct Channel {
        pub name: String,
        pub output: bool,
        pub selected: bool,
        pub visible: bool,
        pub x: f32,
        pub y: f32,
    }
    #[derive(Debug)]
    pub struct Row {
        pub label: String,
        pub y: f32,
        pub alpha: f32,
    }
    #[derive(Default, Debug)]
    pub struct Grid {
        pub width: f32,
        pub text_x: f32,
        pub rows: Vec<Row>,
        pub visible: std::ops::Range<usize>,
        pub channels: Vec<Channel>,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub struct Request {
        pub name: String,
        pub inputs: i32,
        pub outputs: i32,
        pub rate: u32,
        pub mics: Vec<String>,
    }
    #[derive(Debug, PartialEq, Eq)]
    pub struct Mic {
        pub channel: usize,
        pub name: String,
    }
    #[derive(Debug)]
    pub struct Routing {
        pub playback: bool,
        pub mics: Vec<Mic>,
    }
}

impl Grid {
    pub fn size_icons(&self, mic: &mut types::Layout, output: &mut types::Layout) {
        mic.fixed_width(self.width);
        output.fixed_width(self.width);
    }

    pub fn size_rows(
        &self,
        mic: &types::Layout,
        background: &mut types::Layout,
        selector: &mut types::Layout,
    ) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        background.stretch(0.45 * 2.15, mic.height * 0.9).middle(0.);
        selector.stretch(mic.width * 1.75, mic.height * 1.75);
        true
    }
}

impl Channel {
    pub fn place(
        &self,
        icon: &mut types::Layout,
        selector: &mut types::Layout,
        screen_height: f32,
    ) {
        icon.centered(self.x, self.y);
        if self.selected {
            // Derive the center from the actual edges after sizing, preserving
            // the renderer's rounding even for non-square output icons.
            selector.centered(icon.center_x(), icon.center_y(screen_height));
        }
    }
}

pub struct Assignment {
    devices: Vec<Device>,
    positions: Vec<Option<usize>>,
    column: usize,
    grid: Grid,
    top: f32,
    unassigned: f32,
}

const X: f32 = 0.45;
const Y: f32 = 0.18;
const HELP_HEIGHT: f32 = 0.025;
const HELP_BOTTOM: f32 = 0.054;

pub fn assignment(devices: Vec<Device>, colors: Vec<String>) -> Assignment {
    let count = colors.len() + 1;
    let step = (X - 0.5 + X) / count as f32;
    let mut grid = Grid {
        width: X / count as f32 / 1.2,
        text_x: -step * 0.5,
        rows: Vec::with_capacity(devices.len()),
        visible: 0..devices.len(),
        channels: Vec::with_capacity(count),
    };
    for device in &devices {
        grid.rows.push(types::Row {
            label: device.description(),
            y: 0.,
            alpha: 1.0,
        });
    }
    for (i, name) in std::iter::once(String::from("OUT"))
        .chain(colors)
        .enumerate()
    {
        grid.channels.push(Channel {
            output: name == "OUT",
            name,
            selected: i == 0,
            visible: true,
            x: -X + step * 0.5 + i as f32 * step,
            y: 0.0,
        });
    }
    let mut assignment = Assignment {
        devices,
        positions: vec![None; count],
        column: 0,
        grid,
        top: -Y,
        unassigned: Y,
    };
    assignment.update_grid();
    assignment
}

impl Assignment {
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    pub fn incompatible(&self, lines: &[String]) -> bool {
        self.grid.channels.iter().any(|channel| {
            let needle = if channel.output {
                "out="
            } else {
                &channel.name
            };
            lines
                .iter()
                .filter(|line| line.contains(needle))
                .nth(1)
                .is_some()
        })
    }

    /// Check the requested channels against the actual streams, then show
    /// what was opened. A fallback device can satisfy a channel request.
    pub fn load(&mut self, open: &[Route]) -> bool {
        let mut ok = true;
        for (channel, pos) in self.grid.channels.iter().zip(&mut self.positions) {
            let mut found = false;
            let mut actual = None;
            for route in open.iter().filter(|route| route.name == channel.name) {
                found = true;
                if let Some(i) = self.devices.iter().rposition(|d| d.index == route.index) {
                    actual = Some(i);
                }
            }
            ok &= found || pos.is_none();
            *pos = actual;
        }
        self.update_grid();
        ok
    }

    pub fn config(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for device in &self.devices {
            let mut mics = Vec::new();
            let mut output = false;
            for (ch, pos) in self.grid.channels.iter().zip(&self.positions) {
                if pos.is_some_and(|i| self.devices[i].id == device.id) {
                    if ch.output {
                        output = true;
                    } else {
                        mics.push(ch.name.as_str());
                    }
                }
            }
            // Keep separate half-duplex streams when sharing one device.
            if !mics.is_empty() {
                lines.push(format!("dev=\"{}\" mics={}", device.flex, mics.join(",")));
            }
            if output {
                lines.push(format!("dev=\"{}\" out=2", device.flex));
            }
        }
        lines
    }

    pub fn navigate(&mut self, button: NavButton) -> Action {
        use NavButton as B;
        let old = self.column;
        let rows = self.devices.len();
        match button {
            B::Cancel => return Action::Cancel,
            B::Pause => return Action::Pause,
            _ if rows == 0 => return Action::Idle,
            B::Start => return Action::Save,
            B::Left => self.column = old.saturating_sub(1),
            B::Right => self.column = (old + 1).min(self.positions.len() - 1),
            B::Up | B::Down => {
                let row = self.positions[old].unwrap_or(rows);
                let next = if button == B::Up {
                    (row + rows) % (rows + 1)
                } else {
                    (row + 1) % (rows + 1)
                };
                self.positions[old] = (next < rows).then_some(next);
            }
            _ => {}
        }
        self.update_grid();
        Action::Idle
    }

    /// Return the icon and selector scales used to fit the visible rows.
    fn fit_rows(&mut self, height: f32, icon: f32, selector: f32) -> (f32, f32) {
        // The menu logo starts 0.01 below the top and is 0.1 high.
        let top = -height * 0.5 + 0.11 + 0.008;
        let bottom = height * 0.5 - HELP_BOTTOM - HELP_HEIGHT - 0.008;
        // Only one row has the selector. Leave room for it beside a normal row
        // and at both edges, including when it sits on the unassigned line.
        let selected = selector.max(icon);
        let pitch = (selected + icon) * 0.5;
        // Tighten the outline around the icon for long lists.
        let scales = if selected + pitch * self.devices.len() as f32 > bottom - top {
            (0.65, 0.52)
        } else {
            (1., 1.)
        };
        let icon = icon * scales.0;
        let selected = (selector * scales.1).max(icon);
        let pitch = ((selected + icon) * 0.5).max(HELP_HEIGHT);
        let inset = selected.max(HELP_HEIGHT) * 0.5;
        let top = top + inset;
        let bottom = bottom - inset;
        let capacity = ((bottom - top) / pitch).floor() as usize;
        let count = self.devices.len().min(capacity.max(1));
        // Retain the original spacing for short lists wherever it fits.
        let compact = (top.max(-Y), bottom.min(Y));
        let (top, bottom) = if pitch * count as f32 <= compact.1 - compact.0 {
            compact
        } else {
            (top, bottom)
        };
        if self.grid.visible.len() != count || self.top != top || self.unassigned != bottom {
            self.top = top;
            self.unassigned = bottom;
            self.grid.visible.end = self.grid.visible.start + count;
            self.update_grid();
        }
        scales
    }

    fn update_grid(&mut self) {
        let count = self.grid.visible.len();
        let mut first = self.grid.visible.start.min(self.devices.len() - count);
        if let Some(selected) = self.positions[self.column] {
            first = first.clamp((selected + 1).saturating_sub(count), selected);
        }
        self.grid.visible = first..first + count;
        let step = (self.unassigned - self.top) / count.max(1) as f32;
        let output = self.grid.channels[self.column].output;
        for (i, index) in self.grid.visible.clone().enumerate() {
            let row = &mut self.grid.rows[index];
            let device = &self.devices[index];
            row.y = self.top + i as f32 * step;
            let enabled = if output {
                device.outputs
            } else {
                device.inputs
            };
            row.alpha = if enabled == 0 { 0.5 } else { 1.0 };
        }
        for (i, channel) in self.grid.channels.iter_mut().enumerate() {
            channel.selected = i == self.column;
            channel.visible = self.positions[i].is_none_or(|row| self.grid.visible.contains(&row));
            channel.y = self.positions[i].map_or(self.unassigned, |row| self.grid.rows[row].y);
        }
    }
}

impl Device {
    pub fn description(&self) -> String {
        let mut label = format!("{} (", self.name);
        if self.inputs > 0 {
            label.push_str(&format!("{} in", self.inputs));
        }
        if self.outputs > 0 {
            if self.inputs > 0 {
                label.push_str(", ");
            }
            label.push_str(&format!("{} out", self.outputs));
        }
        label.push(')');
        label
    }
}

/// Return the PortAudio host API ID stored in the configuration file.
///
/// The menu sorts available drivers by name, so row numbers vary by machine.
/// Performous reserves 1337 for automatic selection.
///
/// # Errors
///
/// Returns an error for an unrecognized driver name.
pub fn backend(name: &str) -> Result<i32, &'static str> {
    match name {
        "Auto" => Ok(1337),
        "Windows DirectSound" => Ok(1),
        "MME" => Ok(2),
        "ASIO" => Ok(3),
        "Core Audio" | "CoreAudio" => Ok(5),
        "OSS" => Ok(7),
        "ALSA" => Ok(8),
        "Windows WDM-KS" => Ok(11),
        "JACK Audio Connection Kit" => Ok(12),
        "Windows WASAPI" => Ok(13),
        "PulseAudio" => Ok(16),
        _ => Err("Invalid PortAudio HostApiTypeId Specified."),
    }
}

fn lookup(devices: &[Device], name: &str, output: bool, channels: i32) -> Option<usize> {
    let fits = |d: &Device| (if output { d.outputs } else { d.inputs }) >= channels;
    if name.is_empty() {
        return devices.iter().position(fits);
    }
    devices
        .iter()
        .position(|d| fits(d) && d.name == name)
        .or_else(|| {
            devices
                .iter()
                .position(|d| fits(d) && (d.name.contains(name) || d.flex.contains(name)))
        })
}

/// Filter legacy ALSA aliases, then shorten a name only if looking it up
/// again would still find the same device. Keep PortAudio's original IDs.
pub fn enumerate(mut devices: Vec<Device>) -> Vec<Device> {
    use regex::Regex;
    use std::sync::LazyLock;
    static HW: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(hw:[0-9]+,").unwrap());
    static PARENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" \([^\r\n]*\)").unwrap());
    const LEGACY: [&str; 9] = [
        "front",
        "surround40",
        "surround41",
        "surround50",
        "surround51",
        "surround71",
        "iec958",
        "spdif",
        "dmix",
    ];
    devices.retain(|d| !d.name.is_empty() && !LEGACY.iter().any(|s| d.name.contains(s)));
    for d in &mut devices {
        d.flex.clone_from(&d.name);
    }
    for i in 0..devices.len() {
        for (regex, replacement) in [(&*HW, "(hw:,"), (&*PARENS, "")] {
            let candidate = regex.replace_all(&devices[i].flex, replacement);
            if candidate != devices[i].flex
                && lookup(&devices, &candidate, false, 0)
                    .is_none_or(|j| devices[j].id == devices[i].id)
            {
                devices[i].flex = candidate.into_owned();
            }
        }
    }
    devices
}

fn pairs(line: &str) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut fields = std::collections::BTreeMap::new();
    let mut key = String::new();
    let mut value = String::new();
    let mut quoted = false;
    let mut in_key = true;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted && !in_key => {
                if !value.is_empty() {
                    fields.insert(std::mem::take(&mut key), std::mem::take(&mut value));
                    in_key = true;
                }
            }
            ' ' if in_key && !key.is_empty() => {
                return Err(format!("Space in key in string: {line}"));
            }
            '=' if !quoted => {
                if key.is_empty() {
                    return Err(format!("Empty key in string: {line}"));
                }
                in_key = false;
            }
            _ if in_key && c != ' ' => key.push(c),
            _ => value.push(c),
        }
    }
    if !key.is_empty() {
        fields.insert(key, value);
    }
    Ok(fields)
}

pub fn parse(line: &str) -> Result<types::Request, String> {
    let mut request = types::Request {
        name: String::new(),
        inputs: 0,
        outputs: 0,
        rate: crate::playback::MIX_RATE,
        mics: Vec::new(),
    };
    // The ordered map applies "in" before "mics" regardless of line order.
    // Extra inputs are unassigned and do not require allocating empty names.
    for (key, value) in pairs(line)? {
        let invalid = || format!("Syntax error parsing device parameter {key}");
        let number = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
        match key.as_str() {
            "in" | "out" => {
                let channels: i32 = if number.is_empty() {
                    0
                } else {
                    number.parse().map_err(|_| invalid())?
                };
                if channels < 0 {
                    return Err(invalid());
                }
                if key == "in" {
                    request.inputs = channels;
                } else {
                    request.outputs = channels;
                }
            }
            "rate" if number.is_empty() => {}
            "rate" => request.rate = number.parse().map_err(|_| invalid())?,
            "dev" if value.contains('\n') => return Err(invalid()),
            "dev" => request.name = value,
            "mics" => {
                for name in value.split_terminator(',') {
                    request.inputs = request.inputs.checked_add(1).ok_or_else(invalid)?;
                    request.mics.push(name.into());
                }
            }
            _ => return Err(format!("Unknown device parameter {key}")),
        }
    }
    Ok(request)
}

impl types::Request {
    pub fn select(&self, devices: &[Device]) -> usize {
        let output = self.inputs == 0;
        lookup(
            devices,
            &self.name,
            output,
            if output { self.outputs } else { self.inputs },
        )
        .unwrap_or(devices.len())
    }
}

#[derive(Default)]
pub struct Streams {
    playback: bool,
    assigned: std::collections::BTreeSet<String>,
}

pub fn streams() -> Streams {
    Streams::default()
}

impl Streams {
    /// Called only after PortAudio has opened this stream. Failed opens
    /// leave the microphone colors and stereo output free for fallback lines.
    pub fn route(&mut self, request: &types::Request, limit: usize) -> types::Routing {
        let playback = !self.playback && request.outputs == 2;
        self.playback |= playback;
        let mut mics = Vec::new();
        for (channel, name) in request.mics.iter().enumerate() {
            if self.assigned.len() >= limit {
                break;
            }
            if !name.is_empty() && self.assigned.insert(name.clone()) {
                mics.push(types::Mic {
                    channel,
                    name: name.clone(),
                });
            }
        }
        types::Routing { playback, mics }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(count: i32) -> Assignment {
        let devices = (0..count)
            .map(|index| Device {
                id: index,
                index,
                name: format!("USB {index}"),
                flex: format!("USB {index}"),
                inputs: 2,
                outputs: 2,
            })
            .collect();
        assignment(devices, crate::playback::mic_names())
    }

    #[test]
    fn scrolling_follows_the_selected_channel_and_keeps_other_routes() {
        let mut ui = setup(33);
        ui.fit_rows(0.5625, 0.034, 0.06);
        let count = ui.grid.visible.len();
        assert_eq!(count, 12);
        let unassigned = ui.grid.channels[0].y;
        ui.navigate(NavButton::Up);
        assert_eq!(ui.grid.visible.end, 33);
        assert_eq!(ui.grid.channels[0].y, ui.grid.rows[32].y);
        ui.navigate(NavButton::Right);
        assert_eq!(ui.grid.channels[1].y, unassigned);
        ui.navigate(NavButton::Down);
        assert_eq!(ui.grid.visible, 0..count);
        assert!(!ui.grid.channels[0].visible);
        assert_eq!(
            ui.config(),
            ["dev=\"USB 0\" mics=blue", "dev=\"USB 32\" out=2"]
        );
        for _ in 0..count {
            ui.navigate(NavButton::Down);
        }
        assert_eq!(ui.grid.visible, 1..count + 1);
        ui.navigate(NavButton::Left);
        assert!(ui.grid.channels[0].visible);
        assert_eq!(ui.grid.visible.end, 33);
        ui.navigate(NavButton::Down);
        assert_eq!(ui.grid.channels[0].y, unassigned);
    }

    #[test]
    fn resize_fits_whole_rows_between_logo_and_help() {
        let mut ui = setup(33);
        ui.navigate(NavButton::Up);
        ui.fit_rows(0.8, 0.034, 0.06);
        let tall = ui.grid.visible.len();
        ui.fit_rows(0.56, 0.034, 0.06);
        assert!(ui.grid.visible.len() < tall);
        for height in [0.56, 0.75, 0.8] {
            let (icon, selector) = ui.fit_rows(height, 0.034, 0.06);
            let clearance = 0.017 * icon + 0.03 * selector;
            assert_eq!(ui.grid.visible.end, 33);
            let rows = &ui.grid.rows[ui.grid.visible.clone()];
            assert!(rows[0].y - 0.03 * selector >= -height * 0.5 + 0.11);
            assert!(
                rows.windows(2)
                    .all(|pair| pair[1].y - pair[0].y >= clearance)
            );
            let unassigned = ui.grid.channels[1].y;
            assert!(unassigned - rows.last().unwrap().y >= clearance);
            assert!(unassigned + 0.03 * selector <= height * 0.5 - HELP_BOTTOM - HELP_HEIGHT);
        }
        let mut small = setup(3);
        assert_eq!(small.fit_rows(0.75, 0.034, 0.06), (1., 1.));
        assert_eq!(small.grid.visible, 0..3);
        assert_eq!(small.grid.rows[0].y, -Y);
        assert_eq!(small.grid.channels[0].y, Y);
    }
}
