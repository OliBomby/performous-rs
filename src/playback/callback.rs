//! Each PortAudio stream owns its capture routes from before start until
//! close. Opening another device never reallocates an active stream's list.
use super::Output;
use crate::{
    audio::{Microphone, Monitor, microphone, new_monitor},
    devices::types::{Route, Routing},
    settings,
};
use std::sync::{Mutex, OnceLock};

pub struct Capture {
    channels: usize,
    sources: Vec<(usize, Microphone)>,
}

pub fn capture(channels: usize) -> Capture {
    Capture {
        channels,
        sources: Vec::new(),
    }
}

impl Capture {
    pub fn receive(&self, samples: &[f32]) {
        for (channel, mic) in &self.sources {
            mic.capture(samples, self.channels, *channel);
        }
    }
}

struct Input {
    route: usize,
    mic: Microphone,
    rate: f64,
}

#[derive(Default)]
pub struct Inputs {
    mics: Vec<Input>,
    routes: Vec<Route>,
    playback: bool,
}

pub fn inputs() -> Inputs {
    Inputs::default()
}

impl Inputs {
    pub fn connect(
        &mut self,
        stream: &mut Capture,
        index: i32,
        rate: f64,
        routing: &Routing,
    ) -> Result<(), &'static str> {
        if routing.mics.iter().any(|m| m.channel >= stream.channels) {
            return Err("Device doesn't have enough input channels");
        }
        // The device settings screen lists stereo output before its inputs.
        if routing.playback {
            self.playback = true;
            self.routes.push(Route {
                index,
                name: "OUT".into(),
            });
        }
        for source in &routing.mics {
            let mic = microphone(rate, 200)?;
            stream.sources.push((source.channel, mic.clone()));
            self.mics.push(Input {
                route: self.routes.len(),
                mic,
                rate,
            });
            self.routes.push(Route {
                index,
                name: source.name.clone(),
            });
        }
        Ok(())
    }

    pub fn playback(&self) -> bool {
        self.playback
    }
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }
    pub fn count(&self) -> usize {
        self.mics.len()
    }
    pub fn name(&self, index: usize) -> &str {
        &self.routes[self.mics[index].route].name
    }
    pub fn mic(&self, index: usize) -> &Microphone {
        &self.mics[index].mic
    }

    // Output may have started before the first microphone opened. Allocate
    // all resamplers here and publish them together after the last open.
    pub fn activate(&self, output: &Output) {
        if !self.mics.is_empty() {
            output.monitors.0.get_or_init(|| {
                Mutex::new(
                    self.mics
                        .iter()
                        .map(|m| (m.mic.clone(), new_monitor(m.rate)))
                        .collect(),
                )
            });
        }
    }
}

type MonitorBank = Vec<(Microphone, Box<Monitor>)>;

#[derive(Default)]
pub(super) struct Monitors(OnceLock<Mutex<MonitorBank>>);

impl Output {
    pub fn render_block(&self, block: &mut [f32], rate: f64) {
        if !self.begin_block(block) {
            return;
        }
        // Only the stereo callback uses the resamplers. Never wait here.
        if let Some(bank) = self.monitors.0.get()
            && settings::attenuate(block)
            && let Ok(mut monitors) = bank.try_lock()
        {
            for (mic, monitor) in monitors.iter_mut() {
                monitor.mix_capture(mic, block, rate);
            }
        }
        self.finish_block(block);
    }
}
