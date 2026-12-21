//! Compute instrument gains in chart order. The stage keeps the command
//! storage. The audio thread may still hold an earlier frame's track names.
use super::Stage;
use crate::library::types::{Chart, Music};
use std::sync::Arc;

#[derive(Debug, Copy, Clone)]
struct Mix {
    instrumental: bool,
    vocals: bool,
    mute: bool,
    single: bool,
}

#[derive(Clone)]
pub struct Stream {
    pub name: Arc<str>,
    pub volume: f64,
    pub bend: Option<f64>,
}

#[derive(Default)]
pub(super) struct Level {
    count: u32,
    volume: f64,
    bend: f64,
}

// The original map may gain an empty key during mixing. Its new size
// affects the next frame, never the command list being prepared now.
pub(crate) struct MixPlan<'a> {
    pub streams: &'a [Stream],
    pub insert: Option<&'static str>,
}

impl<'a> MixPlan<'a> {
    pub(crate) fn commit(self, music: &mut Music) -> &'a [Stream] {
        if let Some(name) = self.insert {
            music.entry(name);
        }
        self.streams
    }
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
                bend: None,
            });
        }
        let stream = &mut self.streams[index];
        if stream.name.as_ref() != name {
            stream.name = name.into();
        }
        stream.update(mix, level);
        stream
    }

    pub fn vocal_mix(&mut self, music: &mut Music, mute: bool) -> &[Stream] {
        self.plan_vocals(music, mute).commit(music)
    }

    pub fn band_mix(&mut self, music: &mut Music, mute: bool) -> &[Stream] {
        self.plan_band(music, mute).commit(music)
    }

    pub(crate) fn plan_mix(&mut self, chart: &Chart, mute: bool) -> MixPlan<'_> {
        if chart.has_controllers() {
            self.plan_band(&chart.music, mute)
        } else {
            self.plan_vocals(&chart.music, mute)
        }
    }

    fn plan_vocals(&mut self, music: &Music, mute: bool) -> MixPlan<'_> {
        let instrumental = music.track_file("Instrumental");
        if instrumental.is_none_or(<[u8]>::is_empty) {
            return MixPlan {
                streams: &[],
                insert: instrumental.is_none().then_some("Instrumental"),
            };
        }
        let vocals = music.track_file("Vocals");
        let mix = Mix {
            instrumental: true,
            vocals: vocals.is_some_and(|file| !file.is_empty()),
            mute,
            single: false,
        };
        for (index, name) in ["background", "Instrumental", "Vocals"]
            .into_iter()
            .enumerate()
        {
            self.set_stream(index, mix, name, false);
        }
        MixPlan {
            streams: &self.streams[..3],
            insert: vocals.is_none().then_some("Vocals"),
        }
    }

    fn plan_band(&mut self, music: &Music, mute: bool) -> MixPlan<'_> {
        let instrumental = music.track_file("Instrumental");
        let count = music.stems.len();
        let mix = Mix {
            instrumental: instrumental.is_some_and(|file| !file.is_empty()),
            vocals: !music.track("Vocals").is_empty(),
            mute,
            single: count <= 1,
        };
        for (index, stem) in music.stems.iter().enumerate() {
            self.set_stream(index, mix, &stem.name, true);
        }
        // Looking up the instrumental while processing the last (background)
        // entry in the original map adds a missing key for the next frame.
        let background_last = music.stems.last().is_some_and(|s| s.name == "background");
        MixPlan {
            streams: &self.streams[..count],
            insert: (instrumental.is_none() && background_last).then_some("Instrumental"),
        }
    }
}

impl Stream {
    fn update(&mut self, mix: Mix, level: Option<&Level>) {
        self.volume = 1.;
        self.bend = None;
        if let Some(level) = level.filter(|level| level.count > 0) {
            self.volume = level.volume / f64::from(level.count);
            if mix.single {
                self.volume = self.volume.max(0.333);
            }
            self.bend = Some(level.bend);
        }
        let background = !mix.vocals && !mix.mute;
        match self.name.as_ref() {
            "Vocals" => self.volume = f64::from(!mix.mute),
            "background" if mix.instrumental && !background => self.volume = 0.0,
            "Instrumental" if background => self.volume = 0.0,
            _ => {}
        }
    }
}

#[test]
fn stream_mix_averages_correctness_sums_bends_and_selects_stems() {
    let mut scene = crate::sing::stage();
    scene.translate_stem("Guitar", "Gitarre".into());
    let mut mix = Mix {
        instrumental: true,
        vocals: false,
        mute: false,
        single: false,
    };
    scene.instrument("Gitarre", 0.125, 0.5);
    scene.instrument("Gitarre", 0.375, 0.75);
    let s = scene.set_stream(0, mix, "Guitar", true);
    assert_eq!((s.volume, s.bend), (0.25, Some(1.25)));
    mix.single = true;
    assert_eq!(scene.set_stream(0, mix, "Guitar", true).volume, 0.333);
    scene.begin_mix();
    let s = scene.set_stream(0, mix, "Guitar", true);
    assert_eq!((s.volume, s.bend), (1.0, None));
    let mut volume = |mix, name| scene.set_stream(0, mix, name, false).volume;
    for (vocals, mute, expected) in [
        (false, false, [1., 0., 1.]),
        (true, false, [0., 1., 1.]),
        (true, true, [0., 1., 0.]),
        (false, true, [0., 1., 0.]),
    ] {
        mix.vocals = vocals;
        mix.mute = mute;
        assert_eq!(
            ["background", "Instrumental", "Vocals"].map(|n| volume(mix, n)),
            expected
        );
    }
}

#[test]
fn steady_mixes_borrow_the_chart_without_requesting_another_edit() {
    let mut scene = super::stage();
    let mut chart = crate::library::empty_chart(0);
    let initial = scene.plan_mix(&chart, false);
    assert_eq!(initial.insert, Some("Instrumental"));
    assert!(chart.music.stems.is_empty());
    assert!(initial.commit(&mut chart.music).is_empty());
    assert_eq!(scene.plan_mix(&chart, true).insert, None);

    chart.music.set_track("Instrumental", b"inst.ogg");
    let vocal = scene.plan_mix(&chart, false);
    assert_eq!(vocal.insert, Some("Vocals"));
    assert_eq!(vocal.commit(&mut chart.music).len(), 3);
    assert_eq!(scene.plan_mix(&chart, true).insert, None);

    chart.band = crate::guitar::cached_band(false, false, true);
    chart.music = Music::default();
    chart.music.set_track("background", b"song.ogg");
    let band = scene.plan_mix(&chart, false);
    assert_eq!(band.insert, Some("Instrumental"));
    assert_eq!(band.commit(&mut chart.music).len(), 1);
    let next = scene.plan_mix(&chart, false);
    assert_eq!(next.insert, None);
    assert_eq!(next.streams.len(), 2);
}
