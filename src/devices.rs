//! PortAudio device assignment, verification and layout. The order of the
//! microphone names is supplied by the platform's existing color registry.
mod art;
mod backends;
mod panel;
#[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
mod portaudio;
#[cfg(not(any(feature = "portaudio", feature = "native-tests")))]
mod offline {
    use super::ffi::{Api, DeviceInfo};

    // A core built without an audio driver has no device catalog.
    pub enum Discovery {}

    impl Discovery {
        pub(super) fn api_count(&self) -> i32 {
            match *self {}
        }
        pub(super) fn api_index(&self, _: i32) -> i32 {
            match *self {}
        }
        pub(super) fn describe(&self, _: i32) -> Result<Api<'_>, crate::HostError> {
            match *self {}
        }
        pub(super) fn device(&self, _: i32, _: i32) -> Result<DeviceInfo<'_>, crate::HostError> {
            match *self {}
        }
    }
}

pub use art::{DeviceScreen, device_screen};
pub(crate) use backends::{backend_name, discover_report};
use backends::{detect, discover_names};
#[cfg(feature = "native-tests")]
use backends::{preferred_backend, resolve_api};
mod startup;
#[cfg(feature = "portaudio")]
mod stream;
use crate::input::ffi::NavButton;
#[cfg(feature = "native-tests")]
use crate::playback::Inputs;
use ffi::{Action, Channel, Device, Grid, Route};
pub(crate) use startup::open_audio;
pub use startup::{Callback, Session};
#[cfg(feature = "native-tests")]
use startup::{idle_session, test_audio, test_streams};

#[allow(unsafe_code)]
#[cfg_attr(not(performous_bridge), performous_shared_types::data)]
#[cxx::bridge(namespace = "devices")]
mod native {
    // SAFETY: the factory borrows requests synchronously. Each returned
    // name points into PortAudio descriptors for the lifetime of discovery.
    // Streams stay pinned in the session. PortAudio receives
    // only shared access to its callback until the stream is closed.
    #[cfg(feature = "native-tests")]
    unsafe extern "C++" {
        type Discovery;
        #[cfg(feature = "portaudio")]
        fn live_streams(self: &Discovery) -> bool;
        fn api_count(self: &Discovery) -> i32;
        fn api_index(self: &Discovery, api: i32) -> i32;
        fn describe(self: &Discovery, index: i32) -> Result<Api<'_>>;
        fn device(self: &Discovery, api: i32, local: i32) -> Result<DeviceInfo<'_>>;
        fn open_stream(self: &Discovery, spec: &StreamSpec) -> Result<UniquePtr<NativeStream>>;
    }

    #[cfg(feature = "native-tests")]
    unsafe extern "C++" {
        include!("streamhost.hh");
        type NativeStream;
        fn start_stream(self: Pin<&mut NativeStream>, callback: Box<Callback>) -> Result<()>;
        fn stop_stream(self: Pin<&mut NativeStream>) -> Result<()>;
        fn close_stream(self: Pin<&mut NativeStream>) -> StreamClose<'_>;
    }

    #[cfg(feature = "native-tests")]
    extern "C++" {
        include!("performous-core/src/playback.rs.h");
        #[namespace = "playback"]
        type Output = crate::playback::Output;
        include!("performous-core/src/settings.rs.h");
        #[namespace = "settings"]
        type Field = crate::settings::ffi::Field;
        #[namespace = "settings"]
        type Registry = crate::settings::Registry;
        #[namespace = "settings"]
        type Labels = crate::settings::ffi::Labels;
    }

    #[derive(Default, Debug)]
    struct Device {
        id: i32,
        index: i32,
        name: String,
        flex: String,
        inputs: i32,
        outputs: i32,
    }
    #[cfg(any(not(feature = "portaudio"), feature = "native-tests"))]
    #[derive(Default, Debug)]
    struct DeviceInfo<'a> {
        index: i32,
        name: &'a [u8],
        inputs: i32,
        outputs: i32,
    }
    #[cfg(any(not(feature = "portaudio"), feature = "native-tests"))]
    #[derive(Default, Debug)]
    struct Api<'a> {
        kind: i32,
        name: &'a [u8],
        count: i32,
        available: bool,
    }
    struct Lookup {
        index: i32,
        missing: bool,
    }
    #[derive(Debug)]
    struct Route {
        index: i32,
        name: String,
    }
    struct StreamSpec {
        index: i32,
        inputs: i32,
        outputs: i32,
        rate: u32,
        latency: f32,
        flags: u32,
    }
    struct StreamClose<'a> {
        id: usize,
        code: i32,
        message: &'a [u8],
    }
    #[cfg(feature = "native-tests")]
    extern "Rust" {
        type Callback;
        fn receive(self: &Callback, input: &[f32]);
        fn render(self: &Callback, output: &mut [f32]) -> bool;
    }

    #[cfg(feature = "native-tests")]
    extern "Rust" {
        fn preferred_backend() -> i32;
        fn resolve_api(host: &Discovery, backend: i32) -> Result<Lookup>;
        fn detect(host: &Discovery, backend: i32) -> Result<Vec<Device>>;
        fn discover_names(host: &Discovery) -> Result<Vec<String>>;
        fn discover_report(host: &Discovery) -> Result<String>;
        #[derive(ExternType)]
        type Session;
        fn idle_session() -> Box<Session>;
        #[cxx_name = "open_audio"]
        fn test_audio(
            host: &Discovery,
            labels: &Labels,
            settings: &Registry,
        ) -> Result<Box<Session>>;
        fn restart_audio(
            self: &mut Session,
            host: &Discovery,
            labels: &Labels,
            settings: &Registry,
        ) -> Result<()>;
        #[cxx_name = "start_streams"]
        fn test_streams(
            host: &Discovery,
            selected: &str,
            rules: &[Field],
            limit: usize,
            settings: &Registry,
        ) -> Result<Box<Session>>;
        fn restart_streams(
            self: &mut Session,
            host: &Discovery,
            selected: &str,
            rules: &[Field],
            limit: usize,
            settings: &Registry,
        ) -> Result<()>;
        type Inputs;
        fn count(self: &Inputs) -> usize;
        fn routes(self: &Inputs) -> &[Route];
        fn inputs(self: &Session) -> &Inputs;
        fn output(self: &Session) -> &Output;
        fn toggle_pause(self: &Session);
        fn is_open(self: &Session) -> bool;
        fn load_effect(self: &mut Session, name: &str, path: &[u8]) -> Result<()>;
        fn unload_effect(self: &mut Session, name: &str) -> Result<()>;
    }
}

// Only the discovery results and opened streams cross the hardware
// boundary. The routing plan and settings screen stay with the game.
pub mod ffi {
    pub use super::native::*;
    #[cfg(not(any(feature = "portaudio", feature = "native-tests")))]
    pub use super::offline::Discovery;
    #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
    pub use super::portaudio::Discovery;
    #[cfg(not(feature = "native-tests"))]
    pub use crate::settings::ffi::{Field, Labels};
    pub use crate::{input::ffi::NavButton, textures::ffi::Layout};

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
    pub fn size_icons(&self, mic: &mut ffi::Layout, output: &mut ffi::Layout) {
        mic.fixed_width(self.width);
        output.fixed_width(self.width);
    }

    pub fn size_rows(
        &self,
        mic: &ffi::Layout,
        background: &mut ffi::Layout,
        selector: &mut ffi::Layout,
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
    pub fn place(&self, icon: &mut ffi::Layout, selector: &mut ffi::Layout, screen_height: f32) {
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
}

const X: f32 = 0.45;
const Y: f32 = 0.18;

pub fn assignment(devices: Vec<Device>, colors: Vec<String>) -> Assignment {
    let count = colors.len() + 1;
    let height = 2.0 * Y / devices.len().max(1) as f32;
    let step = (X - 0.5 + X) / count as f32;
    let mut grid = Grid {
        width: (X / count as f32 / 1.2).min(height / 1.1),
        text_x: -step * 0.5,
        rows: Vec::with_capacity(devices.len()),
        channels: Vec::with_capacity(count),
    };
    for (i, device) in devices.iter().enumerate() {
        grid.rows.push(ffi::Row {
            label: device.description(),
            y: -Y + i as f32 * height,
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
            x: -X + step * 0.5 + i as f32 * step,
            y: 0.0,
        });
    }
    let mut assignment = Assignment {
        devices,
        positions: vec![None; count],
        column: 0,
        grid,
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
            B::CANCEL => return Action::Cancel,
            B::PAUSE => return Action::Pause,
            _ if rows == 0 => return Action::Idle,
            B::START => return Action::Save,
            B::LEFT => self.column = old.saturating_sub(1),
            B::RIGHT => self.column = (old + 1).min(self.positions.len() - 1),
            B::UP | B::DOWN => {
                let row = self.positions[old].unwrap_or(rows);
                let next = if button == B::UP {
                    (row + rows) % (rows + 1)
                } else {
                    (row + 1) % (rows + 1)
                };
                self.positions[old] = (next < rows).then_some(next);
            }
            _ => {}
        }
        // The original checks the previous column against the number of
        // channels even when the device list is longer than that.
        if self.positions[old].is_some_and(|i| i > self.positions.len()) {
            self.positions[old] = None;
        }
        self.update_grid();
        Action::Idle
    }

    fn update_grid(&mut self) {
        let output = self.grid.channels[self.column].output;
        for (row, device) in self.grid.rows.iter_mut().zip(&self.devices) {
            let enabled = if output {
                device.outputs
            } else {
                device.inputs
            };
            row.alpha = if enabled == 0 { 0.5 } else { 1.0 };
        }
        let step = 2.0 * Y / self.devices.len().max(1) as f32;
        for (i, channel) in self.grid.channels.iter_mut().enumerate() {
            channel.selected = i == self.column;
            channel.y = -Y + self.positions[i].unwrap_or(self.devices.len()) as f32 * step;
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

pub fn parse(line: &str) -> Result<ffi::Request, String> {
    let mut request = ffi::Request {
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

impl ffi::Request {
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
    pub fn route(&mut self, request: &ffi::Request, limit: usize) -> ffi::Routing {
        let playback = !self.playback && request.outputs == 2;
        self.playback |= playback;
        let mut mics = Vec::new();
        for (channel, name) in request.mics.iter().enumerate() {
            if self.assigned.len() >= limit {
                break;
            }
            if !name.is_empty() && self.assigned.insert(name.clone()) {
                mics.push(ffi::Mic {
                    channel,
                    name: name.clone(),
                });
            }
        }
        ffi::Routing { playback, mics }
    }
}
