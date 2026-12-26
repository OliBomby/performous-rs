//! Companion-file lookup in the same order as the desktop parser.
use super::scan::native_path;
#[cfg(not(all(windows, target_env = "gnu")))]
use super::scan::path;
use super::types::{Music, Stem};
use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

pub struct MediaPath<'a> {
    pub bytes: &'a [u8],
}
pub struct Asset {
    pub slot: usize,
    pub file: Vec<u8>,
}
#[derive(Default)]
pub struct Discovery {
    pub scanned: bool,
    fingerprint: u64,
    pub found: Vec<Asset>,
    // The parser reports every match, but only the last fills a field.
    pub(super) earlier: Vec<Asset>,
    pub missing: Vec<Asset>,
}

const AUDIO: &[&str] = &["mp3", "m4a", "ogg", "opus", "aac"];
const PICTURES: &[&str] = &["png", "jpeg", "jpg", "webp", "svg"];
const MOVIES: &[&str] = &["avi", "mpg", "mpeg", "flv", "mov", "mp4", "mkv", "m4v", "webm"];

// Repeated fields are deliberate. A more specific rule gets first pick of
// the available files after all explicit paths have been reserved.
#[derive(Clone, Copy)]
enum Pattern {
    Image(&'static [&'static str]),
    Audio(&'static [&'static str]),
    Midi(bool),
    Video,
}
use Pattern::*;

const VISUALS_AND_MIDI: &[(usize, Pattern)] = &[
    (0, Image(&["cover", "album", "label", "banner", "bn", "[co]"])),
    (1, Image(&["background", "bg", "[bg]"])),
    (0, Image(&[])),
    (1, Image(&[])),
    (2, Video),
    (3, Midi(true)),
    (3, Midi(false)),
];

// Audio slots follow the four picture, video and MIDI fields. Try the
// patterns for each stem in priority order before moving to the next stem.
const FIRST_AUDIO_SLOT: usize = 4;
// Preview reserves its filename but is discarded before playback.
const FIRST_PLAYABLE_SLOT: usize = FIRST_AUDIO_SLOT + 1;
const STEM_RULES: &[(&str, &[Pattern])] = &[
    ("Preview", &[Audio(&["preview"])]),
    ("Guitar", &[Audio(&["guitar"])]),
    ("Bass", &[Audio(&["bass", "rhythm"])]),
    ("Drums", &[Audio(&["drums", "drums_1"])]),
    ("Drums snare", &[Audio(&["drums_2"])]),
    ("Drums cymbals", &[Audio(&["drums_3"])]),
    ("Drums toms", &[Audio(&["drums_4"])]),
    ("Keyboard", &[Audio(&["keyboard", "keys"])]),
    ("Coop guitar", &[Audio(&["guitar_coop"])]),
    ("Rhythm guitar", &[Audio(&["guitar_rhythm"])]),
    ("Vocals", &[Audio(&["vocals_1"]), Audio(&["vocals"])]),
    ("Vocals backing", &[Audio(&["vocals_2"])]),
    ("background", &[Audio(&["song", "songs"]), Audio(&[])]),
];
const FIELD_COUNT: usize = FIRST_AUDIO_SLOT + STEM_RULES.len();

fn discovery_rules() -> impl Iterator<Item = (usize, Pattern)> {
    let audio = (FIRST_AUDIO_SLOT..)
        .zip(STEM_RULES)
        .flat_map(|(slot, (_, patterns))| patterns.iter().map(move |&pattern| (slot, pattern)));
    VISUALS_AND_MIDI.iter().copied().chain(audio)
}

enum Kind {
    Picture(Vec<u8>),
    Sound(Vec<u8>),
    Midi { notes: bool },
    Movie,
}

struct Candidate {
    file: PathBuf,
    regular: bool,
    kind: Kind,
}

impl Candidate {
    // Classify each basename once. A file with an unrelated extension
    // can never win a slot, so skip its path allocation and sorting.
    fn from_entry(entry: &fs::DirEntry) -> Option<Self> {
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        let dot = name.iter().rposition(|&b| b == b'.')?;
        let stem = &name[..dot];
        let ext = &name[dot + 1..];
        let has_extension = |list: &[&str]| list.iter().any(|e| ext.eq_ignore_ascii_case(e.as_bytes()));
        let kind = if has_extension(AUDIO) {
            Kind::Sound(stem.to_ascii_lowercase())
        } else if has_extension(PICTURES) {
            Kind::Picture(stem.to_ascii_lowercase())
        } else if has_extension(MOVIES) {
            Kind::Movie
        } else if ext.eq_ignore_ascii_case(b"mid") {
            Kind::Midi {
                notes: stem.eq_ignore_ascii_case(b"notes"),
            }
        } else {
            return None;
        };
        Some(Self {
            file: entry.path(),
            regular: entry.file_type().is_ok_and(|kind| kind.is_file()),
            kind,
        })
    }

    fn matches(&self, pattern: Pattern) -> bool {
        match (&self.kind, pattern) {
            (Kind::Picture(stem), Image(names)) => {
                names.is_empty() || names.iter().any(|n| stem.ends_with(n.as_bytes()))
            }
            (Kind::Sound(stem), Audio(names)) => names.is_empty() || names.iter().any(|n| stem == n.as_bytes()),
            (Kind::Midi { notes }, Midi(required)) => !required || *notes,
            (Kind::Movie, Video) => true,
            _ => false,
        }
    }
}

fn sort_files(files: &mut [Candidate]) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        files.sort_unstable_by(|a, b| a.file.as_os_str().encode_wide().cmp(b.file.as_os_str().encode_wide()));
    }
    #[cfg(not(windows))]
    files.sort_unstable_by(|a, b| a.file.cmp(&b.file));
}

// Use the sorted discovery inputs, including files that lost a match.
// Directory timestamps alone can miss additions within one clock tick.
// A change in the standard hasher just causes a fresh header scan.
fn fingerprint(files: &[Candidate]) -> u64 {
    let mut hash = DefaultHasher::new();
    for file in files {
        file.file.file_name().hash(&mut hash);
        if matches!(file.kind, Kind::Midi { .. }) {
            super::file_clock::write_time(&file.file).ok().hash(&mut hash);
        }
    }
    hash.finish()
}

// Retain just the last folder for each scan reader. Multi-chart folders
// share the sorted discovery inputs, but each chart reserves its own files.
// Playback and manual reloads always use a fresh listing.
#[derive(Default)]
pub(super) struct Listing {
    folder: Option<PathBuf>,
    files: Vec<Candidate>,
    fingerprint: u64,
}

impl Listing {
    pub(super) fn collect(
        &mut self,
        folder: &Path,
        entries: impl Iterator<Item = io::Result<fs::DirEntry>>,
    ) -> io::Result<()> {
        let mut name = self.folder.take().unwrap_or_default();
        self.files.clear();
        for entry in entries {
            if let Some(file) = Candidate::from_entry(&entry?) {
                self.files.push(file);
            }
        }
        sort_files(&mut self.files);
        self.fingerprint = fingerprint(&self.files);
        folder.clone_into(&mut name);
        self.folder = Some(name);
        Ok(())
    }

    pub(super) fn inspect(&mut self, folder: &Path) -> io::Result<u64> {
        if self.folder.as_ref().map(|p| p.as_os_str()) != Some(folder.as_os_str()) {
            self.collect(folder, fs::read_dir(folder)?)?;
        }
        Ok(self.fingerprint)
    }

    // Only trust an exact regular directory entry. Links, case aliases,
    // paths outside the folder and large shared listings use a direct stat.
    pub(super) fn known_file(&self, path: &Path) -> bool {
        self.files.len() <= 32
            && self
                .files
                .iter()
                .any(|file| file.regular && file.file.as_os_str() == path.as_os_str())
    }
}

// Compare existing files by identity. This also covers hard links, parent
// components and case aliases without changing the path stored in the chart.
#[cfg(unix)]
fn audio_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = path.metadata().ok()?;
    metadata.is_file().then(|| (metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn audio_identity(path: &Path) -> Option<same_file::Handle> {
    same_file::Handle::from_path(path).ok()
}

pub fn discover(root: &[u8], fields: &[MediaPath<'_>]) -> io::Result<Discovery> {
    discover_with_instrumental(root, fields, &[], &mut Listing::default())
}

fn discover_with_instrumental(
    root: &[u8],
    fields: &[MediaPath<'_>],
    instrumental: &[u8],
    listing: &mut Listing,
) -> io::Result<Discovery> {
    if fields.len() != FIELD_COUNT {
        return Err(io::Error::other("Invalid media field count"));
    }
    let mut result = Discovery::default();
    let mut explicit = [None; FIELD_COUNT];
    let mut missing = [false; FIELD_COUNT];
    for (slot, field) in fields.iter().enumerate() {
        if field.bytes.is_empty() {
            result.scanned = true;
        } else {
            let file = native_path(field.bytes)?;
            explicit[slot] = Some(file);
            missing[slot] = !listing.known_file(file) && !file.is_file();
            result.scanned |= missing[slot];
        }
    }
    if !result.scanned {
        return Ok(result);
    }

    // Repeated rules log a missing explicit file in each position.
    for (slot, _) in discovery_rules() {
        if missing[slot] {
            result.missing.push(Asset {
                slot,
                file: fields[slot].bytes.to_vec(),
            });
        }
    }

    // Instrumental has no automatic rule, but its file is still taken.
    // Metadata resolves paths against an absolute base even on relative scans.
    let instrumental = native_path(instrumental)?;
    let reserved = |path: &Path| path == instrumental || explicit.contains(&Some(path));
    let folder = native_path(root)?;
    let base = folder.is_relative().then(|| media_base(root)).transpose()?;
    result.fingerprint = listing.inspect(folder)?;
    let mut files: smallvec::SmallVec<[&Candidate; 8]> = listing
        .files
        .iter()
        .filter(|file| {
            !reserved(&file.file)
                && !base
                    .as_deref()
                    .zip(file.file.file_name())
                    .is_some_and(|(dir, name)| reserved(&Path::new(dir).join(name)))
        })
        .collect();
    if files.is_empty() {
        return Ok(result);
    }
    let mut claimed: HashSet<_> = explicit[FIRST_PLAYABLE_SLOT..]
        .iter()
        .flatten()
        .copied()
        .chain((!instrumental.as_os_str().is_empty()).then_some(instrumental))
        .filter_map(audio_identity)
        .collect();
    let mut assigned = [false; FIELD_COUNT];
    for (slot, rule) in discovery_rules() {
        if files.is_empty() {
            break;
        }
        if assigned[slot] || explicit[slot].is_some() {
            continue;
        }
        // Claim the winning stem before the next rule can pick an alias.
        // The preview slot is discarded, so only playable stems claim files.
        let Some(i) = files.iter().rposition(|file| {
            file.matches(rule)
                && (slot < FIRST_PLAYABLE_SLOT || audio_identity(&file.file).is_none_or(|id| claimed.insert(id)))
        }) else {
            continue;
        };
        // Earlier candidates appear in the diagnostic and remain
        // available to the following rules, including generic covers.
        for file in files[..i].iter().filter(|file| file.matches(rule)) {
            result.earlier.push(Asset {
                slot,
                file: file.file.as_os_str().as_encoded_bytes().to_vec(),
            });
        }
        result.found.push(Asset {
            slot,
            file: files.remove(i).file.as_os_str().as_encoded_bytes().to_vec(),
        });
        assigned[slot] = true;
    }
    Ok(result)
}

impl Music {
    // The preview slot is cleared after discovery. Reserve its name and the
    // instrument names even for audio formats outside the parser's list.
    pub(crate) fn reserved_stem(path: &Path) -> bool {
        let Some(stem) = path.file_stem() else {
            return false;
        };
        STEM_RULES
            .iter()
            .filter(|(track, _)| *track != "background")
            .flat_map(|(_, patterns)| *patterns)
            .any(|rule| match rule {
                Audio(names) => names.iter().any(|name| stem.eq_ignore_ascii_case(name)),
                _ => false,
            })
    }

    fn index(&self, name: &str) -> Result<usize, usize> {
        self.stems.binary_search_by(|stem| stem.name.as_ref().cmp(name))
    }

    pub fn backing_audio(&self) -> &[u8] {
        self.track("background")
    }

    pub fn track(&self, name: &str) -> &[u8] {
        self.index(name).map_or(&[], |i| self.stems[i].file.as_slice())
    }

    pub(crate) fn has_track(&self, name: &str) -> bool {
        !self.track(name).is_empty()
    }

    // Empty slots matter for preview identity but never open a decoder.
    pub(crate) fn playable_stems(&self) -> impl Iterator<Item = &Stem> + Clone {
        self.stems.iter().filter(|stem| !stem.file.is_empty())
    }

    // Keep entries in the original map's lexical order for decoder creation,
    // stream commands and diagnostics. Empty entries count for preview identity.
    fn entry(&mut self, name: &'static str) -> &mut Vec<u8> {
        let i = self.index(name).unwrap_or_else(|i| {
            self.stems.insert(
                i,
                Stem {
                    name: name.into(),
                    file: Vec::new(),
                },
            );
            i
        });
        &mut self.stems[i].file
    }

    pub fn set_track(&mut self, name: &str, file: &[u8]) {
        match self.index(name) {
            Ok(i) => file.clone_into(&mut self.stems[i].file),
            Err(i) => self.stems.insert(
                i,
                Stem {
                    name: name.to_owned().into(),
                    file: file.into(),
                },
            ),
        }
    }

    pub fn same_files(&self, other: &Self) -> bool {
        self.stems.len() == other.stems.len() && self.stems.iter().zip(&other.stems).all(|(a, b)| {
            a.name == b.name
                && (a.file == b.file
                    || matches!((super::native_path(&a.file), super::native_path(&b.file)), (Ok(a), Ok(b)) if a == b))
        })
    }

    pub(super) fn restore(slots: &[String; 14]) -> Self {
        let mut stems: Vec<_> = super::cache::track_names()
            .zip(slots)
            .map(|(name, file)| Stem {
                name: name.into(),
                file: file.as_bytes().into(),
            })
            .collect();
        stems.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Self { stems }
    }

    pub(super) fn cache_slots(&self) -> Result<[String; 14], std::str::Utf8Error> {
        let mut slots = [const { String::new() }; 14];
        for (slot, name) in slots.iter_mut().zip(super::cache::track_names()) {
            *slot = std::str::from_utf8(self.track(name))?.into();
        }
        Ok(slots)
    }

    pub fn discover(&mut self, root: &[u8], pictures_and_midi: &[MediaPath<'_>]) -> io::Result<Discovery> {
        self.discover_from(root, pictures_and_midi, &mut Listing::default())
    }

    fn discover_from(
        &mut self,
        root: &[u8],
        pictures_and_midi: &[MediaPath<'_>],
        listing: &mut Listing,
    ) -> io::Result<Discovery> {
        if pictures_and_midi.len() != FIRST_AUDIO_SLOT {
            return Err(io::Error::other("Expected cover, background, video and MIDI paths"));
        }
        self.stems.reserve(STEM_RULES.len().saturating_sub(self.stems.len()));
        for &(name, _) in STEM_RULES {
            self.entry(name);
        }
        let fields = std::array::from_fn::<_, FIELD_COUNT, _>(|slot| MediaPath {
            bytes: if slot < FIRST_AUDIO_SLOT {
                pictures_and_midi[slot].bytes
            } else {
                self.track(STEM_RULES[slot - FIRST_AUDIO_SLOT].0)
            },
        });
        let result = discover_with_instrumental(root, &fields, self.track("Instrumental"), listing)?;
        if result.scanned {
            for asset in &result.found {
                if asset.slot >= FIRST_AUDIO_SLOT {
                    let (track, _) = STEM_RULES[asset.slot - FIRST_AUDIO_SLOT];
                    self.set_track(track, &asset.file);
                }
            }
            // Reserve preview files during discovery so they never become
            // the backing audio. Playback previews use the main stems.
            self.entry("Preview").clear();
        }
        Ok(result)
    }
}

#[cfg(all(windows, performous_libcxx))]
use crate::platform::paths::{libcxx_media_base as media_base, libcxx_media_path as resolve};

#[cfg(all(windows, target_env = "gnu", not(performous_libcxx)))]
use crate::platform::paths::{media_base, media_path as resolve};

#[cfg(not(all(windows, target_env = "gnu")))]
fn media_base(root: &[u8]) -> io::Result<PathBuf> {
    let folder = path(root)?;
    if folder.is_absolute() {
        Ok(folder)
    } else {
        Ok(std::env::current_dir()?.join(folder))
    }
}

// Preserve the spelling used by the song in the cache, even when it
// contains parent components. A rooted Windows name inherits the base
// drive. A drive-relative name instead inherits the base directory.
#[cfg(not(all(windows, target_env = "gnu")))]
fn resolve(base: &Path, hint: &str) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::{Component, Path};
        let file = Path::new(hint);
        if !file.has_root() {
            if let (Some(Component::Prefix(drive)), Some(Component::Prefix(root))) =
                (file.components().next(), base.components().next())
            {
                let mut path = PathBuf::from(drive.as_os_str());
                path.push(base.strip_prefix(root.as_os_str()).unwrap_or(base));
                path.push(file.strip_prefix(drive.as_os_str()).unwrap_or(file));
                return path;
            }
        }
    }
    base.join(hint)
}

impl super::types::Chart {
    pub fn import_metadata(&mut self, root: &[u8], meta: &mut crate::charts::types::Metadata) -> io::Result<()> {
        self.info.take_metadata(meta);
        self.timeline.preview = meta.preview_start;
        let folder = media_base(root)?;
        for (dest, hint) in [
            (&mut self.cover, &meta.cover),
            (&mut self.video, &meta.video),
            (&mut self.background, &meta.background),
        ] {
            if !hint.is_empty() {
                *dest = resolve(&folder, hint).into();
            }
        }
        for (track, hint) in [
            ("background", &meta.audio),
            ("Instrumental", &meta.instrumental),
            ("Vocals", &meta.vocals),
        ] {
            if !hint.is_empty() {
                *self.music.entry(track) = resolve(&folder, hint).into_os_string().into_encoded_bytes();
            }
        }
        Ok(())
    }

    pub fn discover_media(&mut self, root: &[u8]) -> io::Result<Discovery> {
        self.discover_from(root, &mut Listing::default())
    }

    pub(super) fn discover_from(&mut self, root: &[u8], listing: &mut Listing) -> io::Result<Discovery> {
        let paths = [&mut self.cover, &mut self.background, &mut self.video, &mut self.midi];
        let fields = paths.each_ref().map(|name| MediaPath { bytes: &name.bytes });
        let result = self.music.discover_from(root, &fields, listing)?;
        if result.scanned {
            self.cache.media_fingerprint = result.fingerprint;
        }
        for asset in &result.found {
            if asset.slot < paths.len() {
                paths[asset.slot].bytes.clone_from(&asset.file);
            }
        }
        Ok(result)
    }

    pub(crate) fn preview_background(&self) -> &[u8] {
        if self.background.bytes.is_empty() {
            &self.cover.bytes
        } else {
            &self.background.bytes
        }
    }
}

#[cfg(all(test, windows, target_env = "gnu"))]
#[test]
fn mingw_song_hints_keep_the_native_directory_spelling() {
    let mut chart = super::empty_chart(0);
    let mut meta = crate::charts::types::Metadata {
        cover: r"\art\cover.jpg".into(),
        background: r"\\share\wall.jpg".into(),
        video: "E:film.avi".into(),
        audio: "../track.ogg".into(),
        instrumental: "C:音楽.ogg".into(),
        vocals: "D:/vocals.ogg".into(),
        ..Default::default()
    };
    chart.import_metadata(b"D:/Songs/Artist/", &mut meta).unwrap();
    assert_eq!(chart.video.bytes, b"E:/Songs/Artist/film.avi");
    assert_eq!(chart.cover.bytes, br"D:\art\cover.jpg");
    #[cfg(not(performous_libcxx))]
    assert_eq!(chart.background.bytes, br"D:\\share\wall.jpg");
    #[cfg(performous_libcxx)]
    assert_eq!(chart.background.bytes, br"\\share\wall.jpg");
    assert_eq!(chart.music.track("background"), b"D:/Songs/Artist/../track.ogg");
    assert_eq!(chart.music.track("Instrumental"), "C:/Songs/Artist/音楽.ogg".as_bytes());
    assert_eq!(chart.music.track("Vocals"), b"D:/vocals.ogg");
}
