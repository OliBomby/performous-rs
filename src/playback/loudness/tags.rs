//! Write tags to a sibling file. A decoder which already opened the original
//! keeps reading it, and failed or interrupted writes never truncate it.
use super::{DecoderStop, active, warn};
use crate::playback::reader;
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

pub(super) fn is_audio(path: &Path) -> bool {
    match FileType::from_path(path) {
        Some(FileType::Mp4) => path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("m4a") || s.eq_ignore_ascii_case("m4b")),
        Some(_) => true,
        None => false,
    }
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
    fn open(path: &'a Path, stop: &DecoderStop) -> Result<Option<Self>> {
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
            || reader::has_gain(path.as_os_str().as_encoded_bytes(), stop)?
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

    fn write(mut self, gain: &str, peak: &str, stop: &DecoderStop) -> Result<()> {
        if !active(stop) {
            return Ok(());
        }
        self.check_source()?;
        let mut temp = NamedTempFile::new_in(self.path.parent().ok_or("missing parent")?)?;
        let copy = temp.as_file_mut();
        let input = self.source.as_file_mut();
        input.rewind()?;

        // Limit the copy to the original length and check cancellation every MiB.
        let mut remaining = self.original.len();
        while remaining > 0 {
            if !active(stop) {
                return Ok(());
            }
            let chunk = remaining.min(1024 * 1024);
            if io::copy(&mut input.take(chunk), copy)? != chunk {
                return Err("song truncated during analysis".into());
            }
            remaining -= chunk;
        }

        if !active(stop) {
            return Ok(());
        }
        copy.rewind()?;
        self.tag.save(copy, gain, peak)?;
        if !active(stop) {
            return Ok(());
        }
        copy.set_permissions(self.original.permissions())?;
        copy.sync_all()?;
        verify_tags(copy, gain, peak)?;
        self.check_source()?;
        if active(stop) {
            temp.persist(self.path)?;
        }
        Ok(())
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

pub(super) fn process(paths: &[PathBuf], stop: &DecoderStop) {
    let mut targets = Vec::new();
    for path in paths {
        if !active(stop) {
            return;
        }
        match Target::open(path, stop) {
            Ok(Some(target)) => targets.push(target),
            Ok(None) => (),
            Err(_) if !active(stop) => return,
            Err(e) => warn(format!(
                "Cannot inspect {} for ReplayGain: {e}",
                path.display()
            )),
        }
    }
    if targets.is_empty() || !active(stop) {
        return;
    }
    // A common gain preserves the relative levels of a song's stems.
    let files = targets.iter().map(|target| target.path);
    let (db, peak) = match reader::measure(files, stop) {
        Ok(values) => values,
        Err(_) if !active(stop) => return,
        Err(error) => {
            let file = targets[0].path.display();
            warn(format!("Cannot measure {file}: {error}"));
            return;
        }
    };
    let gain = format!("{db:+.2} dB");
    let peak = format!("{peak:.8}");
    for target in targets {
        let path = target.path;
        if let Err(error) = target.write(&gain, &peak, stop)
            && active(stop)
        {
            warn(format!("Cannot tag {}: {error}", path.display()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let target = Target::open(&path, &stop).unwrap().unwrap();
        stop.request();
        fs::remove_file(&path).unwrap();
        target.write("+2.00 dB", "0.50000000", &stop).unwrap();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn replacement_with_the_same_length_and_timestamp_survives_analysis() {
        let (dir, path) = test_song();
        let stop = DecoderStop::default();
        let target = Target::open(&path, &stop).unwrap().unwrap();
        let original = dir.path().join("old.aac");
        fs::rename(&path, &original).unwrap();
        fs::copy(&original, &path).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(target.original.modified().unwrap())
            .unwrap();
        assert!(target.write("+2.00 dB", "0.50000000", &stop).is_err());
        assert_eq!(fs::read(&path).unwrap(), fs::read(&original).unwrap());
    }

    #[test]
    fn concurrent_edits_leave_the_original_in_place() {
        let (dir, path) = test_song();
        let stop = DecoderStop::default();
        let target = Target::open(&path, &stop).unwrap().unwrap();
        let mut edited = fs::read(&path).unwrap();
        edited.extend(b"external edit");
        fs::write(&path, &edited).unwrap();
        assert!(target.write("+2.00 dB", "0.50000000", &stop).is_err());
        assert_eq!(fs::read(&path).unwrap(), edited);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
