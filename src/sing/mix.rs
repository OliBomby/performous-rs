//! Compute instrument gains in chart order. The stage keeps the command
//! storage. The audio thread may still hold an earlier frame's track names.
use super::Stage;
use crate::library::types::{Chart, Music};
use crate::playback::inactive_backing;
use std::sync::Arc;

#[derive(Debug, Copy, Clone)]
struct Mix {
    inactive: Option<&'static str>,
    mute: bool,
    single: bool,
}

#[derive(Clone)]
pub struct Stream {
    pub name: Arc<str>,
    pub volume: f64,
    pub bend: f64,
}

#[derive(Default)]
pub(super) struct Level {
    count: u32,
    volume: f64,
    bend: f64,
}

pub(super) fn accumulate(
    levels: &mut std::collections::HashMap<String, Level>,
    name: &str,
    correctness: f64,
    whammy: f64,
) {
    let level = match levels.get_mut(name) {
        Some(level) => level,
        None => levels.entry(name.into()).or_default(),
    };
    level.count += 1;
    level.volume += correctness;
    level.bend += whammy;
}

impl Stage {
    pub fn begin_mix(&mut self) {
        for level in self.levels.values_mut() {
            *level = Level::default();
        }
    }

    pub fn instrument(&mut self, name: &str, correctness: f64, whammy: f64) {
        accumulate(&mut self.levels, name, correctness, whammy);
    }

    pub fn translate_stem(&mut self, name: &str, label: String) {
        if label != name {
            self.labels.insert(name.into(), label);
        } else {
            self.labels.remove(name);
        }
    }

    fn set_stream(&mut self, index: usize, mix: Mix, name: &str, translate: bool) -> &Stream {
        let label = if translate {
            self.labels.get(name).map_or(name, String::as_str)
        } else {
            name
        };
        let level = self.levels.get(label);
        if index == self.streams.len() {
            self.streams.push(Stream {
                name: name.into(),
                volume: 1.,
                bend: 0.,
            });
        }
        let stream = &mut self.streams[index];
        if stream.name.as_ref() != name {
            stream.name = name.into();
        }
        stream.update(mix, level);
        stream
    }

    pub(crate) fn plan_mix(&mut self, chart: &Chart, mute: bool) -> &[Stream] {
        if chart.has_controllers() {
            self.band_mix(&chart.music, mute)
        } else {
            self.vocal_mix(&chart.music, mute)
        }
    }

    pub fn vocal_mix(&mut self, music: &Music, mute: bool) -> &[Stream] {
        let mix = Mix {
            inactive: inactive_backing(music, mute),
            mute,
            single: false,
        };
        let names: &[&str] = if !music.track("Instrumental").is_empty() {
            &["background", "Instrumental", "Vocals"]
        } else if !music.track("Vocals").is_empty() {
            &["Vocals"]
        } else {
            &[]
        };
        for (index, &name) in names.iter().enumerate() {
            self.set_stream(index, mix, name, false);
        }
        &self.streams[..names.len()]
    }

    pub fn band_mix(&mut self, music: &Music, mute: bool) -> &[Stream] {
        let stems = music.stems.iter().filter(|stem| !stem.file.is_empty());
        let count = stems.clone().count();
        let mix = Mix {
            inactive: inactive_backing(music, mute),
            mute,
            single: count <= 1,
        };
        for (index, stem) in stems.enumerate() {
            self.set_stream(index, mix, &stem.name, true);
        }
        &self.streams[..count]
    }
}

impl Stream {
    fn update(&mut self, mix: Mix, level: Option<&Level>) {
        self.volume = 1.;
        self.bend = 0.;
        if let Some(level) = level.filter(|level| level.count > 0) {
            self.volume = level.volume / f64::from(level.count);
            if mix.single {
                self.volume = self.volume.max(0.333);
            }
            self.bend = level.bend;
        }
        match self.name.as_ref() {
            "Vocals" => self.volume = f64::from(!mix.mute),
            name if Some(name) == mix.inactive => self.volume = 0.,
            _ => {}
        }
    }
}

#[test]
fn stream_mix_averages_correctness_sums_bends_and_selects_stems() {
    let mut scene = crate::sing::stage();
    scene.translate_stem("Guitar", "Gitarre".into());
    let mut mix = Mix {
        inactive: None,
        mute: false,
        single: false,
    };
    scene.instrument("Gitarre", 0.125, 0.5);
    scene.instrument("Gitarre", 0.375, 0.75);
    let s = scene.set_stream(0, mix, "Guitar", true);
    assert_eq!((s.volume, s.bend), (0.25, 1.25));
    mix.single = true;
    assert_eq!(scene.set_stream(0, mix, "Guitar", true).volume, 0.333);
    scene.begin_mix();
    let s = scene.set_stream(0, mix, "Guitar", true);
    assert_eq!((s.volume, s.bend), (1.0, 0.));
    let mut files = Music::default();
    files.set_track("background", b"song.ogg");
    files.set_track("Instrumental", b"inst.ogg");
    for (vocals, mute, expected) in [
        (false, false, [1., 0., 1.]),
        (true, false, [0., 1., 1.]),
        (true, true, [0., 1., 0.]),
        (false, true, [0., 1., 0.]),
    ] {
        files.set_track("Vocals", if vocals { b"vocals.ogg" } else { b"" });
        let streams = scene.vocal_mix(&files, mute);
        assert_eq!([0, 1, 2].map(|i| streams[i].volume), expected);
    }
}

#[test]
fn singing_honors_vocal_mute_without_a_separate_instrumental() {
    let mut scene = super::stage();
    let mut chart = crate::library::empty_chart(0);
    chart.music.set_track("background", b"song.ogg");
    chart.music.set_track("Vocals", b"vocals.ogg");
    for (mute, expected) in [(true, 0.), (false, 1.)] {
        let streams = scene.plan_mix(&chart, mute);
        let vocals = streams
            .iter()
            .find(|s| s.name.as_ref() == "Vocals")
            .unwrap();
        assert_eq!(vocals.volume, expected);
        assert!(
            streams
                .iter()
                .all(|s| s.name.as_ref() == "Vocals" || s.volume == 1.)
        );
    }
}

#[test]
fn mixing_ignores_empty_cached_stems() {
    let mut scene = super::stage();
    let mut chart = crate::library::empty_chart(0);
    assert!(scene.plan_mix(&chart, false).is_empty());
    chart.music.set_track("Instrumental", b"inst.ogg");
    let streams = scene.plan_mix(&chart, false);
    assert_eq!(streams.len(), 3);
    assert_eq!(streams[1].volume, 1.);
    chart.band = crate::guitar::cached_band(false, false, true);
    chart.music.set_track("Instrumental", b"");
    chart.music.set_track("background", b"song.ogg");
    scene.instrument("background", 0.1, 0.);
    let streams = scene.plan_mix(&chart, false);
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].volume, 0.333);
}
