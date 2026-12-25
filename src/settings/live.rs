//! Single settings read by the audio, scoring and web threads. Each value
//! is independent, so a change can be observed without locking or allocating.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

static SVG_LOD: AtomicU32 = AtomicU32::new(1.5_f32.to_bits());
static MUSIC: AtomicU32 = AtomicU32::new(0);
static PREVIEW: AtomicU32 = AtomicU32::new(0);
static EFFECT: AtomicU32 = AtomicU32::new(0);
static NORMALIZE: AtomicBool = AtomicBool::new(true);
static BS_ROFORMER: AtomicBool = AtomicBool::new(false);
static WRITE_REPLAYGAIN_TAGS: AtomicBool = AtomicBool::new(false);
static MONITOR: AtomicBool = AtomicBool::new(false);
static RATIO: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static ROUND_TRIP: AtomicU32 = AtomicU32::new(0);
static DIFFICULTY: AtomicU32 = AtomicU32::new(0);
static PLAYLIST_TIMEOUT: AtomicU32 = AtomicU32::new(15);
static CONFIRMATION_HORIZON: AtomicU32 = AtomicU32::new(8);
pub(super) const FIFO: u16 = 61;

pub fn publish(name: &str, value: f64) {
    match name {
        "graphic/svg_lod" => SVG_LOD.store((value as f32).to_bits(), Relaxed),
        "audio/music_volume" => MUSIC.store(value as u32, Relaxed),
        "audio/preview_volume" => PREVIEW.store(value as u32, Relaxed),
        "audio/fail_volume" => EFFECT.store(value as u32, Relaxed),
        "audio/normalize_songs" => NORMALIZE.store(value != 0.0, Relaxed),
        "audio/off_vocal_model" => BS_ROFORMER.store(value == 1., Relaxed),
        "audio/write_replaygain_tags" => WRITE_REPLAYGAIN_TAGS.store(value != 0.0, Relaxed),
        "audio/pass-through" => MONITOR.store(value != 0.0, Relaxed),
        "audio/pass-through_ratio" => RATIO.store((value as f32).to_bits(), Relaxed),
        "audio/round-trip" => ROUND_TRIP.store((value as f32).to_bits(), Relaxed),
        "game/difficulty" => DIFFICULTY.store(value as u32, Relaxed),
        "game/confirmation_horizon" => CONFIRMATION_HORIZON.store(value as u32, Relaxed),
        "game/playlist_screen_timeout" => PLAYLIST_TIMEOUT.store(value as u32, Relaxed),
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OffVocalModel {
    Mdx,
    BsRoformer,
}

pub(crate) fn off_vocal_model() -> OffVocalModel {
    if BS_ROFORMER.load(Relaxed) {
        OffVocalModel::BsRoformer
    } else {
        OffVocalModel::Mdx
    }
}

pub fn normalize_songs() -> bool {
    NORMALIZE.load(Relaxed)
}

pub fn write_replaygain_tags() -> bool {
    WRITE_REPLAYGAIN_TAGS.load(Relaxed)
}

pub(crate) fn svg_lod() -> f32 {
    f32::from_bits(SVG_LOD.load(Relaxed))
}

pub fn music_volume(preview: bool) -> u32 {
    if preview {
        PREVIEW.load(Relaxed)
    } else {
        MUSIC.load(Relaxed)
    }
}

pub(crate) fn effect_volume() -> u32 {
    EFFECT.load(Relaxed)
}
pub fn difficulty() -> u32 {
    DIFFICULTY.load(Relaxed)
}
pub(crate) fn round_trip() -> f32 {
    f32::from_bits(ROUND_TRIP.load(Relaxed))
}
pub(crate) fn confirmation_horizon() -> f64 {
    match CONFIRMATION_HORIZON.load(Relaxed) {
        minutes if minutes >= u32::from(FIFO) => f64::INFINITY,
        minutes => f64::from(minutes) * 60.,
    }
}

pub(crate) fn playlist_timeout() -> u32 {
    PLAYLIST_TIMEOUT.load(Relaxed)
}

pub(crate) fn attenuate(output: &mut [f32]) -> bool {
    if !MONITOR.load(Relaxed) {
        return false;
    }
    let gain = 1.0 / f32::from_bits(RATIO.load(Relaxed));
    if gain != 1.0 && gain.is_finite() {
        for sample in output {
            *sample *= gain;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_vocal_model_follows_the_audio_menu_and_factory_reset() {
        use crate::settings::{item, settings, types::Layer};

        let mut loader = settings();
        loader
            .apply(include_str!("../../data/config/schema.xml"), Layer::Schema)
            .unwrap();
        let entry = loader
            .finish()
            .items
            .into_iter()
            .find(|entry| entry.name == "audio/off_vocal_model")
            .unwrap();
        let mut choice = item(entry);
        assert_eq!(off_vocal_model(), OffVocalModel::Mdx);
        choice.change(1);
        assert_eq!(off_vocal_model(), OffVocalModel::BsRoformer);
        assert!(choice.should_save("audio/off_vocal_model", false).unwrap());
        choice.restore(true);
        assert_eq!(off_vocal_model(), OffVocalModel::Mdx);
    }

    #[test]
    fn workers_see_settings_without_accessing_the_menu() {
        publish("audio/normalize_songs", 0.0);
        assert!(!normalize_songs());
        publish("audio/normalize_songs", 1.0);
        assert!(normalize_songs());
        publish("audio/preview_volume", 75.0);
        publish("audio/music_volume", 80.0);
        publish("audio/fail_volume", 25.0);
        publish("audio/pass-through", 1.0);
        publish("audio/pass-through_ratio", 2.0);
        publish("audio/round-trip", -0.035);
        publish("game/difficulty", 2.0);
        publish("game/playlist_screen_timeout", 10.0);
        std::thread::spawn(|| {
            assert_eq!(music_volume(false), 80);
            assert_eq!(music_volume(true), 75);
            assert_eq!(effect_volume(), 25);
            assert_eq!(round_trip(), -0.035);
            assert_eq!(difficulty(), 2);
            assert_eq!(playlist_timeout(), 10);
            let mut out = [0.5, -0.75];
            assert!(attenuate(&mut out));
            assert_eq!(out, [0.25, -0.375]);
        })
        .join()
        .unwrap();
        publish("audio/pass-through", 0.0);
        let mut out = [0.5, -0.75];
        assert!(!attenuate(&mut out));
        assert_eq!(out, [0.5, -0.75]);
    }
}
