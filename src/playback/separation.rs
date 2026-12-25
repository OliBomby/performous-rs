//! One low-priority job per desktop. It owns its decoder, so seeking,
//! restarting or leaving the stage doesn't interrupt a long CPU render.
mod assets;
mod mdx;
mod model;

use super::{DecoderStop, alternates, reader};
use crate::library::{native_path, types::Music};
use crate::logging::{
    record_message,
    types::{Level, System},
};
use std::io::{self, BufWriter, Write};
use std::num::{NonZeroU8, NonZeroU32};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::thread::{self, JoinHandle};
use tempfile::NamedTempFile;
use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub(super) struct Generator(Option<Job>);

struct Job {
    backing: Vec<u8>,
    progress: Arc<AtomicU8>,
    stop: Arc<DecoderStop>,
    worker: JoinHandle<Option<PathBuf>>,
}

impl Generator {
    pub(super) fn start(&mut self, music: &Music) -> String {
        if let Some(job) = &self.0 {
            if job.backing != music.backing_audio() {
                return "Generating off-vocal audio for another song".into();
            }
            return match job.progress.load(Ordering::Relaxed) {
                0 => "Preparing off-vocal model…".into(),
                percent => format!("Generating off-vocal audio… {percent}%"),
            };
        }
        if music.backing_audio().is_empty() {
            return "No backing audio to separate".into();
        }
        if !music.track("Instrumental").is_empty() {
            return "Instrumental already available".into();
        }
        if !music.track("Vocals").is_empty() {
            return "Separate vocals available (Ctrl+V)".into();
        }
        let backing = music.backing_audio().to_vec();
        let music = music.clone();
        let stop = Arc::new(DecoderStop::default());
        let progress = Arc::new(AtomicU8::new(0));
        let cancel = Arc::clone(&stop);
        let status = Arc::clone(&progress);
        let worker = thread::Builder::new()
            .name("off-vocal".into())
            .spawn(move || {
                super::loudness::performous_background_thread();
                match crate::cli::catch_task(|| {
                    generate(&music, &cancel, &status, &crate::assets::locations().cache)
                        .map_err(|e| e.to_string())
                })
                .and_then(|r| r)
                {
                    Ok(path) => Some(path),
                    Err(message) => {
                        record_message(
                            System::Audio,
                            Level::Warning,
                            format!("Off-vocal generation failed: {message}"),
                        );
                        None
                    }
                }
            });
        match worker {
            Ok(worker) => {
                self.0 = Some(Job {
                    backing,
                    progress,
                    stop,
                    worker,
                });
                "Preparing off-vocal audio…".into()
            }
            Err(_) => "Could not start off-vocal generation".into(),
        }
    }

    pub(super) fn finished(&mut self) -> Option<(Vec<u8>, Option<PathBuf>)> {
        if !self.0.as_ref()?.worker.is_finished() {
            return None;
        }
        let job = self.0.take()?;
        Some((job.backing, job.worker.join().ok().flatten()))
    }
}

impl Drop for Generator {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            job.stop.request();
            let _ = job.worker.join();
        }
    }
}

fn off_vocal(path: &Path) -> bool {
    let Some(stem) = path.file_stem() else {
        return false;
    };
    let name: String = stem
        .to_string_lossy()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    ["offvocal", "instrumental", "novocals", "karaoke"]
        .iter()
        .any(|marker| name.contains(marker))
}

fn generate(
    music: &Music,
    stop: &DecoderStop,
    progress: &AtomicU8,
    cache: &Path,
) -> Result<PathBuf> {
    let backing = dunce::canonicalize(native_path(music.backing_audio())?)?;
    let duration = reader::probe_duration(music.backing_audio(), stop)?;
    if !duration.is_finite() || duration <= 0. {
        return Err("Unknown backing duration".into());
    }
    let existing = alternates::find(music, &backing, stop, |file| {
        if file == backing {
            Some(duration)
        } else if off_vocal(file) {
            reader::probe_duration(file.as_os_str().as_encoded_bytes(), stop).ok()
        } else {
            None
        }
    });
    if let Some(file) = existing.into_iter().next() {
        return Ok(file);
    }
    let output = backing.with_extension("off-vocal.ogg");
    if output.try_exists()? {
        return Err("An off-vocal file already exists".into());
    }
    if stop.stopped() {
        return Err(io::Error::from(io::ErrorKind::Interrupted).into());
    }
    let temp = NamedTempFile::new_in(output.parent().ok_or("Missing song directory")?)?;
    if cache.as_os_str().is_empty() {
        return Err("Missing Performous cache path".into());
    }
    let cache = cache.join("separation/1.24.2");
    let mut model = model::Model::open(assets::prepare(&cache, stop)?)?;
    progress.store(1, Ordering::Relaxed);
    render(&backing, duration, temp, &output, stop, progress, |data| {
        model.predict(data)
    })?;
    Ok(output)
}

fn render(
    backing: &Path,
    duration: f64,
    mut temp: NamedTempFile,
    output: &Path,
    stop: &DecoderStop,
    progress: &AtomicU8,
    mut predict: impl FnMut(&mut [f32]) -> Result<()>,
) -> Result<()> {
    let tags = super::loudness::off_vocal_tags(backing, stop)?;
    let mut encoder = VorbisEncoderBuilder::new(
        NonZeroU32::new(mdx::RATE).unwrap(),
        NonZeroU8::new(2).unwrap(),
        BufWriter::new(temp.as_file_mut()),
    )?
    .bitrate_management_strategy(VorbisBitrateManagementStrategy::Vbr {
        target_bitrate: NonZeroU32::new(192_000).unwrap(),
    })
    .comment_tags(tags)?
    .build()?;
    let mut frames = 0u64;
    let mut channels = [[0f32; 4096]; 2];
    let mut separator = mdx::Separator::new();
    let mut process = |block: &[f32]| {
        separator.push(block, &mut predict, |samples| {
            if stop.stopped() {
                return Err(io::Error::from(io::ErrorKind::Interrupted).into());
            }
            // Deinterleave in bounded blocks and apply Inst HQ 3 compensation.
            for block in samples.as_chunks::<2>().0.chunks(channels[0].len()) {
                let count = block.len();
                for (i, &[left, right]) in block.iter().enumerate() {
                    channels[0][i] = left * 1.022;
                    channels[1][i] = right * 1.022;
                }
                encoder.encode_audio_block([&channels[0][..count], &channels[1][..count]])?;
                frames += count as u64;
            }
            let seconds = frames as f64 / f64::from(mdx::RATE);
            progress.store(
                (100. * seconds / duration).clamp(1., 99.) as u8,
                Ordering::Relaxed,
            );
            Ok(())
        })
    };
    reader::read_blocks(backing, stop, mdx::RATE, 32768, &mut process)?;
    process(&[])?;
    let length = frames as f64 / f64::from(mdx::RATE);
    encoder.finish()?.flush()?;
    if !alternates::matches_duration(duration, length) || stop.stopped() {
        return Err("Incomplete off-vocal audio".into());
    }
    temp.persist_noclobber(output)
        .map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_switch_to_a_generated_ogg_uses_the_original_gain() -> Result<()> {
        use crate::playback::{
            MIX_RATE,
            alternates::{Alternates, Mix},
        };
        use lofty::tag::{ItemKey, Tag, TagExt, TagType};
        use std::time::{Duration, Instant};

        let dir = tempfile::tempdir()?;
        let backing = dir.path().join("song.aac");
        let output = dir.path().join("song.off-vocal.ogg");
        std::fs::copy("tests/replays/channel-change.aac", &backing)?;
        let mut tag = Tag::new(TagType::Id3v2);
        assert!(tag.insert_text(ItemKey::ReplayGainTrackGain, "-6.02 dB".into()));
        assert!(tag.insert_text(ItemKey::ReplayGainTrackPeak, "0.87654321".into()));
        assert!(tag.insert_text(ItemKey::ReplayGainAlbumGain, "-4.50 dB".into()));
        tag.save_to_path(&backing, Default::default())?;
        let original = std::fs::read(&backing)?;
        let stop = DecoderStop::default();
        let mut files = Music::default();
        let filename = backing.as_os_str().as_encoded_bytes();
        files.set_track("background", filename);
        let duration = reader::probe_duration(filename, &stop)?;
        let choices = Alternates::start(files, MIX_RATE, duration, None).unwrap();
        let start = Instant::now();
        while !choices.discovered() {
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
        render(
            &backing,
            duration,
            NamedTempFile::new_in(dir.path())?,
            &output,
            &stop,
            &AtomicU8::default(),
            |_| Ok(()),
        )?;
        assert_eq!(std::fs::read(&backing)?, original);
        let encoded = output.as_os_str().as_encoded_bytes();
        assert!((reader::probe_duration(encoded, &stop)? - duration).abs() < 0.05);
        reader::inspect_audio(encoded, &stop, |codec| {
            let tags = codec.gain_tags()?;
            assert_eq!(tags.track_gain, b"-6.02 dB");
            assert_eq!(tags.track_peak, b"0.87654321");
            assert_eq!(codec.metadata(c"REPLAYGAIN_ALBUM_GAIN")?, b"-4.50 dB");
            Ok(())
        })?;
        assert!(choices.generated(filename, output));
        assert_eq!(choices.cycle().as_deref(), Some("song.off-vocal.ogg"));
        let mut mix = Mix::Chart;
        let start = Instant::now();
        loop {
            choices.update(&mut mix, 0, 960);
            if let Mix::File(stream) = &mix {
                assert!((stream.gain - 0.5).abs() < 0.001);
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    #[test]
    #[ignore = "downloads the pinned ONNX runtime and UVR weights"]
    fn native_inference() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let stop = DecoderStop::default();
        let cache = std::env::var_os("PERFORMOUS_TEST_MODEL_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| dir.path().to_owned());
        let source = dir.path().join("song.aac");
        std::fs::copy("tests/replays/channel-change.aac", &source)?;
        let mut music = Music::default();
        music.set_track("background", source.as_os_str().as_encoded_bytes());
        let progress = AtomicU8::default();
        let output = generate(&music, &stop, &progress, &cache)?;
        assert!(reader::has_gain(
            output.as_os_str().as_encoded_bytes(),
            &stop
        )?);
        assert_eq!(
            output,
            dunce::canonicalize(dir.path())?.join("song.off-vocal.ogg")
        );
        let mut ogg = vorbis_rs::VorbisDecoder::new(std::fs::File::open(&output)?)?;
        assert_eq!(ogg.sampling_frequency().get(), mdx::RATE);
        assert_eq!(ogg.channels().get(), 2);
        let mut peak = 0f32;
        while let Some(block) = ogg.decode_audio_block()? {
            for channel in block.samples() {
                peak = channel.iter().copied().map(f32::abs).fold(peak, f32::max);
            }
        }
        assert!(peak > 0.);
        // A second request must work without the model or any network access.
        assert_eq!(generate(&music, &stop, &progress, Path::new(""))?, output);
        Ok(())
    }

    #[test]
    fn failed_prediction_leaves_no_partial_file_and_existing_output_wins_a_race() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = Path::new("tests/replays/channel-change.aac");
        let stop = DecoderStop::default();
        let duration = reader::probe_duration(source.as_os_str().as_encoded_bytes(), &stop)?;
        let output = dir.path().join("out.ogg");
        for race in [false, true] {
            let result = render(
                source,
                duration,
                NamedTempFile::new_in(dir.path())?,
                &output,
                &stop,
                &AtomicU8::default(),
                |_| {
                    if !race {
                        return Err("inference failed".into());
                    }
                    std::fs::write(&output, b"existing")?;
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert_eq!(std::fs::read_dir(dir.path())?.count(), usize::from(race));
        }
        assert_eq!(std::fs::read(output)?, b"existing");
        Ok(())
    }
}
