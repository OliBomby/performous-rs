//! Write tags to a sibling file. A decoder which already opened the original
//! keeps reading it, and failed or interrupted writes never truncate it.
use super::{
    DecoderStop, active,
    cache::{Cache, Stem},
    warn,
};
use lofty::{
    config::{ParseOptions, WriteOptions},
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    flac::FlacFile,
    ogg::{OpusFile, SpeexFile, VorbisComments, VorbisFile},
    probe::Probe,
    tag::{ItemKey, Tag, TagExt},
};
use same_file::Handle;
use std::fs::{self, File, Metadata};
use std::io::{self, BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Most tagged files need only a metadata read. Leave missing, malformed
// and unsupported tags to FFmpeg, which also sees stream side data and R128.
fn has_track_gain(path: &Path) -> Result<bool> {
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(false);
    let file = Probe::open(path)?
        .options(options)
        .guess_file_type()?
        .read()?;
    Ok(file.tags().iter().any(|tag| {
        let Some(gain) = tag.get_string(ItemKey::ReplayGainTrackGain) else {
            return false;
        };
        let tags = crate::playback::types::GainTags {
            track_gain: gain.as_bytes(),
            track_peak: &[],
            r128: &[],
            replay: &[],
        };
        tags.gain().source != crate::playback::GainSource::NoneFound
    }))
}

// A conversion to a generic Tag discards unknown Vorbis fields. Edit
// these containers in their original format, including FLAC picture blocks.
enum MetadataTag {
    Comments(VorbisComments),
    Flac(Box<FlacFile>),
    Other(Tag),
}

impl MetadataTag {
    fn open(input: &mut File, mut file: TaggedFile) -> Result<Self> {
        let options = ParseOptions::new().read_properties(false);
        input.rewind()?;
        Ok(match file.file_type() {
            FileType::Flac => Self::Flac(Box::new(FlacFile::read_from(input, options)?)),
            FileType::Vorbis => {
                Self::Comments(VorbisFile::read_from(input, options)?.remove_vorbis_comments())
            }
            FileType::Opus => {
                Self::Comments(OpusFile::read_from(input, options)?.remove_vorbis_comments())
            }
            FileType::Speex => {
                Self::Comments(SpeexFile::read_from(input, options)?.remove_vorbis_comments())
            }
            _ => {
                let kind = file.primary_tag_type();
                Self::Other(file.remove(kind).unwrap_or_else(|| Tag::new(kind)))
            }
        })
    }

    fn save(&mut self, copy: &mut File, gain: &str, peak: &str) -> Result<()> {
        let update = |tag: &mut VorbisComments| {
            tag.insert("REPLAYGAIN_TRACK_GAIN".into(), gain.to_owned());
            tag.insert("REPLAYGAIN_TRACK_PEAK".into(), peak.to_owned());
        };
        let options = WriteOptions::default();
        match self {
            Self::Comments(tag) => {
                update(tag);
                tag.save_to(copy, options)?;
            }
            Self::Flac(file) => {
                let mut tag = file.remove_vorbis_comments().unwrap_or_default();
                update(&mut tag);
                file.set_vorbis_comments(tag);
                file.save_to(copy, options)?;
            }
            Self::Other(tag) => {
                if !tag.insert_text(ItemKey::ReplayGainTrackGain, gain.to_owned())
                    || !tag.insert_text(ItemKey::ReplayGainTrackPeak, peak.to_owned())
                {
                    return Err("unsupported ReplayGain tags".into());
                }
                tag.save_to(copy, options)?;
            }
        }
        Ok(())
    }
}

struct Target<'a> {
    path: &'a Path,
    source: Handle,
    original: Metadata,
    tag: MetadataTag,
}

impl<'a> Target<'a> {
    fn open(path: &'a Path) -> Result<Option<Self>> {
        let Some(kind) = FileType::from_path(path) else {
            return Ok(None);
        };
        if !fs::symlink_metadata(path)?.is_file() {
            return Ok(None);
        }
        let mut source = Handle::from_file(File::open(path)?)?;
        let input = source.as_file_mut();
        let original = input.metadata()?;
        if original.permissions().readonly() {
            return Ok(None);
        }
        let file = Probe::with_file_type(BufReader::new(&mut *input), kind)
            .options(ParseOptions::new().read_properties(false))
            .guess_file_type()?
            .read()?;
        if file
            .tags()
            .iter()
            .any(|tag| tag.get_string(ItemKey::ReplayGainTrackGain).is_some())
        {
            return Ok(None);
        }
        let tag = MetadataTag::open(input, file)?;
        Ok(Some(Self {
            path,
            source,
            original,
            tag,
        }))
    }

    // A replacement may have the same size, timestamps and permissions.
    // Keep the original open through analysis so its file ID cannot be reused.
    fn check_source(&self) -> Result<()> {
        let current = fs::symlink_metadata(self.path)?;
        if !current.is_file()
            || current.permissions() != self.original.permissions()
            || current.len() != self.original.len()
            || current.modified()? != self.original.modified()?
            || Handle::from_path(self.path)? != self.source
        {
            return Err("song changed during analysis".into());
        }
        Ok(())
    }

    fn write(
        mut self,
        gain: &str,
        peak: &str,
        stop: &DecoderStop,
        writing: fn() -> bool,
    ) -> Result<bool> {
        let enabled = || active(stop) && writing();
        if !enabled() {
            return Ok(false);
        }
        self.check_source()?;
        let mut temp = NamedTempFile::new_in(self.path.parent().ok_or("missing parent")?)?;
        let copy = temp.as_file_mut();
        let input = self.source.as_file_mut();
        input.rewind()?;

        // Limit the copy to the original length and check cancellation every MiB.
        let mut remaining = self.original.len();
        while remaining > 0 {
            if !enabled() {
                return Ok(false);
            }
            let chunk = remaining.min(1024 * 1024);
            if io::copy(&mut input.take(chunk), copy)? != chunk {
                return Err("song truncated during analysis".into());
            }
            remaining -= chunk;
        }

        if !enabled() {
            return Ok(false);
        }
        copy.rewind()?;
        self.tag.save(copy, gain, peak)?;
        if !enabled() {
            return Ok(false);
        }
        copy.set_permissions(self.original.permissions())?;
        copy.sync_all()?;
        verify_tags(copy, gain, peak)?;
        self.check_source()?;
        if !enabled() {
            return Ok(false);
        }
        temp.persist(self.path)?;
        Ok(true)
    }
}

fn verify_tags(copy: &mut File, gain: &str, peak: &str) -> Result<()> {
    copy.rewind()?;
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(false);
    let check = Probe::new(BufReader::new(copy))
        .options(options)
        .guess_file_type()?
        .read()?;
    if !check.tags().iter().any(|tag| {
        tag.get_string(ItemKey::ReplayGainTrackGain) == Some(gain)
            && tag.get_string(ItemKey::ReplayGainTrackPeak) == Some(peak)
    }) {
        return Err("written ReplayGain tags did not round-trip".into());
    }
    Ok(())
}

// Keep each writable file open during analysis to detect replacement.
pub(super) fn process(
    paths: &[PathBuf],
    stop: &DecoderStop,
    cache: &Cache,
    writing: fn() -> bool,
) -> bool {
    if !writing() && cache.matching(paths).is_some() {
        return false;
    }
    let mut targets = Vec::new();
    let mut stems = Vec::new();
    for path in paths {
        if !active(stop) {
            return false;
        }
        if !writing() && has_track_gain(path).unwrap_or(false) {
            continue;
        }
        // Acquire the source handle before probing or trusting cached values.
        let target = if writing() {
            Target::open(path)
                .inspect_err(|e| warn(format!("Cannot tag {}: {e}", path.display())))
                .ok()
                .flatten()
        } else {
            None
        };
        match Stem::untagged(path, stop) {
            Ok(Some(stem)) => {
                stems.push(stem);
                targets.extend(target);
            }
            Ok(None) => (),
            Err(_) if !active(stop) => return false,
            Err(e) => warn(format!(
                "Cannot inspect {} for ReplayGain: {e}",
                path.display()
            )),
        }
    }
    let Some((measured, changed)) = cache.measure(stems, stop) else {
        return false;
    };
    let mut tagged = Vec::new();
    if !targets.is_empty() {
        let gain = format!("{:+.2} dB", measured.db);
        let peak = format!("{:.8}", measured.peak);
        for target in targets {
            let path = target.path;
            match target.write(&gain, &peak, stop, writing) {
                Ok(true) => tagged.push(path),
                Err(error) if active(stop) => {
                    warn(format!("Cannot tag {}: {error}", path.display()))
                }
                _ => (),
            }
        }
    }
    if changed || !tagged.is_empty() {
        cache.insert(measured, &tagged);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_usable_track_gain_can_skip_the_decoder_probe() {
        use lofty::tag::TagType;

        let (_dir, path) = test_song();
        assert!(!has_track_gain(&path).unwrap());
        for (text, valid) in [("invalid", false), ("NaN", false), ("+0.00 dB", true)] {
            let mut tag = Tag::new(TagType::Id3v2);
            assert!(tag.insert_text(ItemKey::ReplayGainTrackGain, text.into()));
            tag.save_to_path(&path, WriteOptions::default()).unwrap();
            assert_eq!(has_track_gain(&path).unwrap(), valid, "{text}");
        }
    }

    fn test_song() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.aac");
        fs::copy("tests/replays/channel-change.aac", &path).unwrap();
        (dir, path)
    }

    #[test]
    fn cancelled_write_does_not_reopen_the_source() {
        let (dir, path) = test_song();
        let stop = DecoderStop::default();
        let target = Target::open(&path).unwrap().unwrap();
        stop.request();
        fs::remove_file(&path).unwrap();
        target
            .write("+2.00 dB", "0.50000000", &stop, || true)
            .unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn disabling_tag_export_discards_the_in_progress_copy() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static ENABLED: AtomicBool = AtomicBool::new(true);
        let (dir, path) = test_song();
        let original = fs::read(&path).unwrap();
        let target = Target::open(&path).unwrap().unwrap();
        let wrote = target
            .write("+2.00 dB", "0.50000000", &DecoderStop::default(), || {
                ENABLED.swap(false, Ordering::Relaxed)
            })
            .unwrap();
        assert!(!wrote);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn replacement_with_the_same_length_and_timestamp_survives_analysis() {
        let (dir, path) = test_song();
        let stop = DecoderStop::default();
        let target = Target::open(&path).unwrap().unwrap();
        let original = dir.path().join("old.aac");
        fs::rename(&path, &original).unwrap();
        fs::copy(&original, &path).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(target.original.modified().unwrap())
            .unwrap();
        assert!(
            target
                .write("+2.00 dB", "0.50000000", &stop, || true)
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), fs::read(&original).unwrap());
    }

    #[test]
    fn concurrent_edits_leave_the_original_in_place() {
        let (dir, path) = test_song();
        let stop = DecoderStop::default();
        let target = Target::open(&path).unwrap().unwrap();
        let mut edited = fs::read(&path).unwrap();
        edited.extend(b"external edit");
        fs::write(&path, &edited).unwrap();
        assert!(
            target
                .write("+2.00 dB", "0.50000000", &stop, || true)
                .is_err()
        );
        assert_eq!(fs::read(&path).unwrap(), edited);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
