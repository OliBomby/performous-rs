//! Full mixes beside the backing file are alternatives, never additional stems.
use super::{DecoderStop, reader};
use crate::library::{self, types::Music};
use lofty::file::FileType;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn is_audio(path: &Path) -> bool {
    match FileType::from_path(path) {
        Some(FileType::Mp4) => path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("m4a") || s.eq_ignore_ascii_case("m4b")),
        Some(_) => true,
        None => false,
    }
}

pub(super) fn matches_duration(reference: f64, duration: f64) -> bool {
    const TOLERANCE_SECONDS: f64 = 2.;
    reference > 0. && duration > 0. && (duration - reference).abs() <= TOLERANCE_SECONDS
}

/// Only inspect direct, regular siblings. Resolve the chart's paths first so
/// relative components and links cannot put an existing stem back in the list.
pub(super) fn find(
    files: &Music,
    backing: &Path,
    opened: Option<f64>,
    stop: &DecoderStop,
) -> Vec<PathBuf> {
    let Some(folder) = backing.parent() else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut candidates: Vec<_> = entries
        .flatten()
        .take_while(|_| !stop.stopped())
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .filter(|file| file != backing && is_audio(file) && !Music::reserved_stem(file))
        .collect();
    for stem in &files.stems {
        if candidates.is_empty() || stop.stopped() {
            return Vec::new();
        }
        if stem.name != "background"
            && !stem.file.is_empty()
            && let Ok(path) = library::native_path(&stem.file).and_then(dunce::canonicalize)
        {
            candidates.retain(|file| file != &path);
        }
    }
    let probe =
        |file: &Path| reader::probe_duration(file.as_os_str().as_encoded_bytes(), stop).ok();
    if candidates.is_empty() || stop.stopped() {
        return Vec::new();
    }
    let Some(duration) = opened.or_else(|| probe(backing)) else {
        return Vec::new();
    };
    if !duration.is_finite() || duration <= 0. {
        return Vec::new();
    }
    candidates.sort_unstable();
    candidates.retain(|file| {
        !stop.stopped() && probe(file).is_some_and(|other| matches_duration(duration, other))
    });
    candidates
}
