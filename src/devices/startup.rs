use super::{
    Streams, backend,
    ffi::{Device, Discovery, Labels, Routing, StreamClose, StreamSpec},
    parse,
};
use crate::playback::{Capture, Inputs, MAX_ANALYZERS, Output, capture};
use crate::{
    logging::{
        ffi::{Level, System},
        record,
    },
    settings::{
        Registry,
        ffi::{Field, Item},
    },
};
use std::sync::Arc;

enum Stream {
    #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
    Live(super::stream::Stream),
    #[cfg(feature = "native-tests")]
    Scripted(cxx::UniquePtr<super::ffi::NativeStream>),
}

impl Stream {
    fn open(host: &Discovery, spec: &StreamSpec) -> Result<Self, String> {
        #[cfg(feature = "native-tests")]
        {
            host.open_stream(spec)
                .map(Self::Scripted)
                .map_err(|e| e.to_string())
        }
        #[cfg(not(any(feature = "portaudio", feature = "native-tests")))]
        {
            let _ = spec;
            match *host {}
        }
        #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
        {
            let _ = host;
            super::stream::Stream::open(spec).map(Self::Live)
        }
    }

    fn is_null(&self) -> bool {
        match *self {
            #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
            Self::Live(ref stream) => stream.is_null(),
            #[cfg(feature = "native-tests")]
            Self::Scripted(ref stream) => stream.is_null(),
        }
    }
    fn start(&mut self, callback: Box<Callback>) -> Result<(), String> {
        #[cfg(not(any(feature = "portaudio", feature = "native-tests")))]
        let _ = callback;
        match *self {
            #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
            Self::Live(ref mut stream) => stream.start(callback),
            #[cfg(feature = "native-tests")]
            Self::Scripted(ref mut stream) => stream
                .pin_mut()
                .start_stream(callback)
                .map_err(|e| e.to_string()),
        }
    }
    fn abort(&mut self) -> Result<(), String> {
        match *self {
            #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
            Self::Live(ref mut stream) => stream.stop(),
            #[cfg(feature = "native-tests")]
            Self::Scripted(ref mut stream) => {
                stream.pin_mut().stop_stream().map_err(|e| e.to_string())
            }
        }
    }
    fn close(&mut self) -> StreamClose<'_> {
        match *self {
            #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
            Self::Live(ref mut stream) => stream.close(),
            #[cfg(feature = "native-tests")]
            Self::Scripted(ref mut stream) => stream.pin_mut().close_stream(),
        }
    }
}

pub struct Session {
    devices: Vec<(i32, Stream)>,
    pub(crate) inputs: Inputs,
    pub(crate) output: Arc<Output>,
    pub(crate) sample_order: crate::playback::Effects,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            inputs: Inputs::default(),
            output: Arc::default(),
            sample_order: Default::default(),
        }
    }
}

impl Session {
    pub fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    pub fn output(&self) -> &Output {
        &self.output
    }

    pub fn toggle_pause(&self) {
        self.output.pause(!self.output.paused());
    }

    pub fn menu_music(&self, settings: &Registry) -> crate::graph::AssetResult<()> {
        self.theme_music(settings, "menu.ogg", true)
    }

    pub(crate) fn theme_music(
        &self,
        settings: &Registry,
        file: &str,
        preview: bool,
    ) -> crate::graph::AssetResult<()> {
        let path = settings.theme_path(file)?;
        let suppress = settings.read("audio/suppress_center_channel", Item::flag)?;
        self.output.play_file(&path, preview, suppress, 0.5, 0.0)?;
        Ok(())
    }

    pub fn fade_music(&self, settings: &Registry) -> crate::graph::AssetResult<()> {
        let suppress = settings.read("audio/suppress_center_channel", Item::flag)?;
        self.output.fade_to_silence(1.0, suppress)?;
        Ok(())
    }

    pub fn load_theme_effects(&mut self, settings: &Registry) -> std::io::Result<()> {
        for sample in crate::game::samples() {
            let path = settings.theme_path(&sample.filename)?;
            self.load_effect(&sample.name, &path)?;
        }
        Ok(())
    }

    pub fn restart_audio(
        &mut self,
        host: &Discovery,
        labels: &Labels,
        settings: &Registry,
    ) -> Result<(), Box<dyn std::error::Error>> {
        // Resolve the new configuration before stopping the current streams.
        let backend = settings.setting("audio/backend");
        let backend = backend.get();
        let selected = backend.label(labels)?;
        let rules = settings.setting("audio/devices");
        let rules = rules.get();
        rules.check_list()?;
        self.restart_streams(
            host,
            std::str::from_utf8(&selected)?,
            &rules.value.text,
            MAX_ANALYZERS,
            settings,
        )?;
        Ok(())
    }

    pub fn restart_streams(
        &mut self,
        host: &Discovery,
        selected: &str,
        rules: &[Field],
        limit: usize,
        settings: &Registry,
    ) -> Result<(), String> {
        // The same Session is borrowed by every screen. Drop the old
        // callbacks and mixer before the host lists devices again.
        *self = Self::default();
        configure(self, host, selected, rules, limit, settings)
    }

    pub fn is_open(&self) -> bool {
        !self.devices.is_empty()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Abort every device before closing any. Even an unsuccessful
        // start leaves a live PortAudio handle until this point.
        for (index, stream) in &mut self.devices {
            if let Err(e) = stream.abort() {
                report(
                    Level::Error,
                    format!(
                        "Error stopping audio device={index}, exception=Pa_AbortStream failed: {e}"
                    ),
                );
            }
        }
        // Keep the callback alive through Pa_CloseStream, then release
        // it before closing the next device, including on an error.
        for (_, mut stream) in self.devices.drain(..) {
            let result = stream.close();
            if result.code != 0 {
                close_error(result.id, result.message);
            }
        }
    }
}

pub struct Callback {
    rate: f64,
    capture: Capture,
    output: Option<Arc<Output>>,
}

impl Callback {
    pub(super) fn new(rate: f64, capture: Capture, output: Option<Arc<Output>>) -> Self {
        Self {
            rate,
            capture,
            output,
        }
    }

    // All allocations, including the output reference, precede stream start.
    pub fn receive(&self, input: &[f32]) {
        self.capture.receive(input);
    }

    pub fn render(&self, output: &mut [f32]) -> bool {
        let Some(bus) = &self.output else {
            return false;
        };
        if output.is_empty() {
            return false;
        }
        bus.render_block(output, self.rate);
        true
    }
}

fn close_error(stream: usize, message: &[u8]) {
    let mut error =
        format!("Stream id={stream:#x} failed to close. Exception=Pa_CloseStream failed: ")
            .into_bytes();
    error.extend_from_slice(message);
    record(System::AUDIO, Level::Error, &error);
}

fn report(level: Level, message: String) {
    record(System::AUDIO, level, message.as_bytes());
}

fn assignment_report(device: &Device, routing: &Routing, outputs: i32) -> String {
    let mut message = format!(
        "Using audio device: {}; channels assigned:",
        device.description()
    );
    if !routing.mics.is_empty() {
        message.push_str(&format!(" input={}", routing.mics.len()));
        if outputs > 0 {
            message.push(',');
        }
    }
    if outputs > 0 {
        message.push_str(&format!(" output={outputs}"));
    }
    message
}

fn start_one(
    host: &Discovery,
    streams: &mut Streams,
    session: &mut Session,
    selected: &str,
    rule: &str,
    limit: usize,
    settings: &Registry,
) -> Result<(), String> {
    let request = parse(rule)?;
    let devices = super::detect(host, backend(selected)?)?;
    if request.name.is_empty() {
        let (channels, direction) = if request.inputs != 0 {
            (request.inputs, "input")
        } else {
            (request.outputs, "output")
        };
        report(
            Level::Info,
            format!(
                "Device string empty; will look for a device with at least {channels} {direction} channels."
            ),
        );
    } else {
        report(
            Level::Debug,
            format!("Will try to find device matching dev: {}", request.name),
        );
    }
    let Some(device) = devices.get(request.select(&devices)) else {
        report(
            Level::Warning,
            format!("Audio device={rule}, exception=No such device."),
        );
        return Ok(());
    };
    report(
        Level::Info,
        format!(
            "Found: {}, in: {}, out: {}.",
            device.name, device.inputs, device.outputs
        ),
    );
    if device.outputs < request.outputs {
        return Err("Device doesn't have enough output channels".into());
    }
    // A failed open allows a later rule to claim these channels. Once open,
    // the stream and its assignments survive even if PortAudio fails to start.
    // PortAudio must call back for the first output block. Input-only
    // streams retain the default flags.
    const PRIME_OUTPUT: u32 = 0x08;
    let spec = StreamSpec {
        flags: if request.outputs > 0 { PRIME_OUTPUT } else { 0 },
        index: device.index,
        inputs: request.inputs,
        outputs: request.outputs,
        rate: request.rate,
        // Read latency only after finding a usable device, just before
        // opening each stream. A restart can change it without a new rule.
        latency: settings.read("audio/latency", Item::decimal)?,
    };
    let stream = Stream::open(host, &spec).map_err(|e| format!("Pa_OpenStream failed: {e}"))?;
    if stream.is_null() {
        return Err("Audio stream unavailable".into());
    }
    session.devices.push((device.index, stream));
    let routing = streams.route(&request, limit);
    let rate = f64::from(request.rate);
    let mut capture = capture(request.inputs as usize);
    session
        .inputs
        .connect(&mut capture, device.index, rate, &routing)?;
    let callback = Box::new(Callback::new(
        rate,
        capture,
        routing.playback.then(|| Arc::clone(&session.output)),
    ));
    report(
        Level::Info,
        assignment_report(device, &routing, request.outputs),
    );
    let (_, stream) = session.devices.last_mut().expect("opened stream");
    stream
        .start(callback)
        .map_err(|e| format!("Pa_StartStream: {e}"))
}

pub(crate) fn open_audio(
    host: &Discovery,
    labels: &Labels,
    settings: &Registry,
) -> Result<Session, Box<dyn std::error::Error>> {
    let names = super::discover_names(host)?;
    let binding = settings.setting("audio/backend");
    let mut backend = binding.edit();
    backend.count()?;
    backend.add_backends(&names);
    // The configuration holds the numeric API ID until the menu selects
    // its initial entry. Resolve again using the resulting menu index.
    let initial = backend.label(labels)?;
    backend.select_initial(std::str::from_utf8(&initial)?)?;
    let selected = backend.label(labels)?;
    drop(backend);
    let rules = settings.setting("audio/devices");
    let rules = rules.get();
    rules.check_list()?;
    Ok(start_streams(
        host,
        std::str::from_utf8(&selected)?,
        &rules.value.text,
        MAX_ANALYZERS,
        settings,
    )?)
}

#[cfg(feature = "native-tests")]
pub(super) fn test_audio(
    host: &Discovery,
    labels: &Labels,
    settings: &Registry,
) -> Result<Box<Session>, Box<dyn std::error::Error>> {
    open_audio(host, labels, settings).map(Box::new)
}

#[cfg(feature = "native-tests")]
pub(super) fn idle_session() -> Box<Session> {
    Box::default()
}

#[cfg(feature = "native-tests")]
pub(super) fn test_streams(
    host: &Discovery,
    selected: &str,
    rules: &[Field],
    limit: usize,
    settings: &Registry,
) -> Result<Box<Session>, String> {
    start_streams(host, selected, rules, limit, settings).map(Box::new)
}

fn start_streams(
    host: &Discovery,
    selected: &str,
    rules: &[Field],
    limit: usize,
    settings: &Registry,
) -> Result<Session, String> {
    let mut session = Session::default();
    configure(&mut session, host, selected, rules, limit, settings)?;
    Ok(session)
}

fn configure(
    session: &mut Session,
    host: &Discovery,
    selected: &str,
    rules: &[Field],
    limit: usize,
    settings: &Registry,
) -> Result<(), String> {
    let description = super::discover_report(host)?;
    if !description.is_empty() {
        report(Level::Info, description);
    }
    let mut streams = Streams::default();
    for field in rules {
        let result = std::str::from_utf8(&field.bytes)
            .map_err(|e| e.to_string())
            .and_then(|line| {
                start_one(host, &mut streams, session, selected, line, limit, settings)
            });
        if let Err(error) = result {
            let rule = String::from_utf8_lossy(&field.bytes);
            report(
                Level::Error,
                format!("Audio device={rule}, exception={error}"),
            );
        }
    }
    session.inputs.activate(&session.output);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::ffi::{Mic, Routing};

    #[test]
    fn report_lists_only_channels_assigned_to_the_stream() {
        let device = Device {
            name: "USB".into(),
            inputs: 3,
            outputs: 2,
            ..Default::default()
        };
        let mut routing = Routing {
            playback: false,
            mics: Vec::new(),
        };
        assert_eq!(
            assignment_report(&device, &routing, 2),
            "Using audio device: USB (3 in, 2 out); channels assigned: output=2"
        );
        routing.mics.push(Mic {
            channel: 2,
            name: "red".into(),
        });
        assert_eq!(
            assignment_report(&device, &routing, 2),
            "Using audio device: USB (3 in, 2 out); channels assigned: input=1, output=2"
        );
        assert_eq!(
            assignment_report(&device, &routing, 0),
            "Using audio device: USB (3 in, 2 out); channels assigned: input=1"
        );
    }
}

#[cfg(test)]
mod callback_tests {
    use super::*;
    use crate::playback::{Output, capture};
    use std::sync::Arc;

    #[test]
    fn only_the_assigned_stream_renders_and_it_holds_output_until_close() {
        fn check_shared<T: Send + Sync>() {}
        check_shared::<Callback>();
        let output = Arc::new(Output::default());
        let observer = Arc::downgrade(&output);
        let mut callback = Callback {
            rate: 48000.,
            capture: capture(0),
            output: None,
        };
        let mut samples = [0.375; 512];
        assert!(!callback.render(&mut samples));
        assert_eq!(samples, [0.375; 512]);
        callback.output = Some(output);
        assert!(observer.upgrade().is_some());
        assert!(!callback.render(&mut []));
        assert!(callback.render(&mut samples));
        assert_eq!(samples, [0.; 512]);
        drop(callback);
        assert!(observer.upgrade().is_none());
    }
}
