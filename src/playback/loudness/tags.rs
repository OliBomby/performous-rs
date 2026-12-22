//! Write tags to a sibling file. A decoder which already opened the original
//! keeps reading it, and failed or interrupted writes never truncate it.
use super::{DecoderStop, warn};

use crate::playback::reader;
use lofty::{
    config::{ParseOptions, WriteOptions},
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    flac::FlacFile,
    ogg::{OpusFile, SpeexFile, VorbisComments, VorbisFile},
    probe::Probe,
    tag::{ItemKey, Tag, TagExt},
};
use std::fs::{self, File, Metadata};
use std::io::{self, Seek};
use std::path::{Path, PathBuf};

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

fn read(path: &Path, artwork: bool) -> Result<TaggedFile> {
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(artwork);
    Ok(Probe::open(path)?
        .options(options)
        .guess_file_type()?
        .read()?)
}

// A conversion to a generic Tag discards unknown Vorbis fields. Edit
// these containers in their original format, including FLAC picture blocks.
enum MetadataTag {
    Comments(VorbisComments),
    Flac(Box<FlacFile>),
    Other(Tag),
}

impl MetadataTag {
    fn open(path: &Path, mut file: TaggedFile) -> Result<Self> {
        let options = ParseOptions::new().read_properties(false);
        let mut input = File::open(path)?;
        Ok(match file.file_type() {
            FileType::Flac => Self::Flac(Box::new(FlacFile::read_from(&mut input, options)?)),
            FileType::Vorbis => {
                Self::Comments(VorbisFile::read_from(&mut input, options)?.remove_vorbis_comments())
            }
            FileType::Opus => {
                Self::Comments(OpusFile::read_from(&mut input, options)?.remove_vorbis_comments())
            }
            FileType::Speex => {
                Self::Comments(SpeexFile::read_from(&mut input, options)?.remove_vorbis_comments())
            }
            _ => {
                let kind = file.primary_tag_type();
                Self::Other(file.remove(kind).unwrap_or_else(|| Tag::new(kind)))
            }
        })
    }

    fn save(self, copy: &mut File, gain: &str, peak: &str) -> Result<()> {
        let update = |tag: &mut VorbisComments| {
            tag.insert("REPLAYGAIN_TRACK_GAIN".into(), gain.to_owned());
            tag.insert("REPLAYGAIN_TRACK_PEAK".into(), peak.to_owned());
        };
        let options = WriteOptions::default();
        match self {
            Self::Comments(mut tag) => {
                update(&mut tag);
                tag.save_to(copy, options)?;
            }
            Self::Flac(mut file) => {
                let mut tag = file.remove_vorbis_comments().unwrap_or_default();
                update(&mut tag);
                file.set_vorbis_comments(tag);
                file.save_to(copy, options)?;
            }
            Self::Other(mut tag) => {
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
    original: Metadata,
    tag: MetadataTag,
}

impl<'a> Target<'a> {
    fn open(path: &'a Path, stop: &DecoderStop) -> Result<Option<Self>> {
        let original = fs::metadata(path)?;
        if !original.is_file()
            || original.permissions().readonly()
            || FileType::from_path(path).is_none()
        {
            return Ok(None);
        }
        let file = read(path, true)?;
        if file
            .tags()
            .iter()
            .any(|tag| tag.get_string(ItemKey::ReplayGainTrackGain).is_some())
            || reader::has_gain(path.as_os_str().as_encoded_bytes(), stop)?
        {
            return Ok(None);
        }
        let tag = MetadataTag::open(path, file)?;
        Ok(Some(Self {
            path,
            original,
            tag,
        }))
    }

    fn write(self, db: f64, peak: f64, stop: &DecoderStop) -> Result<()> {
        let gain = format!("{db:+.2} dB");
        let peak = format!("{peak:.8}");
        let mut temp =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or("missing parent")?)?;
        let copy = temp.as_file_mut();
        io::copy(&mut File::open(self.path)?, copy)?;
        copy.rewind()?;
        self.tag.save(copy, &gain, &peak)?;
        copy.set_permissions(self.original.permissions())?;
        copy.sync_all()?;
        let check = read(temp.path(), false)?;
        if !check.tags().iter().any(|tag| {
            tag.get_string(ItemKey::ReplayGainTrackGain) == Some(&gain)
                && tag.get_string(ItemKey::ReplayGainTrackPeak) == Some(&peak)
        }) {
            return Err("written ReplayGain tags did not round-trip".into());
        }
        let current = fs::symlink_metadata(self.path)?;
        if !current.is_file()
            || current.permissions() != self.original.permissions()
            || current.len() != self.original.len()
            || current.modified()? != self.original.modified()?
        {
            return Err("song changed during analysis".into());
        }
        if !stop.stopped() && crate::settings::normalize_songs() {
            temp.persist(self.path)?;
        }
        Ok(())
    }
}

#[test]
fn cancellation_and_concurrent_edits_leave_the_original_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.aac");
    let original = fs::read("tests/replays/channel-change.aac").unwrap();
    fs::write(&path, &original).unwrap();
    let stop = DecoderStop::default();
    let target = Target::open(&path, &stop).unwrap().unwrap();
    stop.request();
    target.write(2., 0.5, &stop).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);

    let stop = DecoderStop::default();
    let target = Target::open(&path, &stop).unwrap().unwrap();
    let mut edited = original;
    edited.extend(b"external edit");
    fs::write(&path, &edited).unwrap();
    assert!(target.write(2., 0.5, &stop).is_err());
    assert_eq!(fs::read(&path).unwrap(), edited);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

pub(super) fn process(paths: &[PathBuf], stop: &DecoderStop) {
    let mut targets = Vec::new();
    for path in paths {
        if stop.stopped() {
            return;
        }
        match Target::open(path, stop) {
            Ok(Some(target)) => targets.push(target),
            Ok(None) => (),
            Err(e) => warn(format!(
                "Cannot inspect {} for ReplayGain: {e}",
                path.display()
            )),
        }
    }
    if targets.is_empty() || stop.stopped() {
        return;
    }
    // A common gain preserves the relative levels of a song's stems.
    let files = targets
        .iter()
        .map(|t| t.path.as_os_str().as_encoded_bytes().to_vec())
        .collect::<Vec<_>>();
    let (db, peak) = match reader::measure(&files, stop) {
        Ok(values) => values,
        Err(error) => {
            if !stop.stopped() {
                warn(format!(
                    "Cannot measure {}: {error}",
                    targets[0].path.display()
                ));
            }
            return;
        }
    };
    for target in targets {
        if stop.stopped() {
            return;
        }
        let path = target.path;
        if let Err(error) = target.write(db, peak, stop) {
            warn(format!("Cannot tag {}: {error}", path.display()));
        }
    }
}
