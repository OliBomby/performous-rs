//! One measurement per mix. Readers copy the entry under the lock, then
//! validate all of its stems without holding up the scanner or other readers.
use super::{DecoderStop, active, warn};
use crate::playback::{GainSource, decoder, reader};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::UNIX_EPOCH;

// Keep ordinary paths readable in JSON. Unix filenames can also contain
// arbitrary bytes, which must round-trip without lossy substitutions.
#[cfg(unix)]
mod filename {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    pub fn serialize<S: Serializer>(path: &Path, out: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(text) => out.serialize_str(text),
            None => out.serialize_bytes(path.as_os_str().as_bytes()),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<PathBuf, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Name {
            Text(String),
            Bytes(Vec<u8>),
        }
        Ok(match Name::deserialize(input)? {
            Name::Text(text) => text.into(),
            Name::Bytes(bytes) => std::ffi::OsString::from_vec(bytes).into(),
        })
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
pub(super) struct Stem {
    #[cfg_attr(unix, serde(with = "filename"))]
    path: PathBuf,
    size: u64,
    modified_ns: i128,
}

impl Stem {
    pub fn untagged(path: &Path, stop: &DecoderStop) -> io::Result<Option<Self>> {
        let stamp = Self::read(path)?;
        let tagged = reader::has_gain(path.as_os_str().as_encoded_bytes(), stop)?;
        Ok((!tagged).then_some(stamp))
    }

    fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::metadata(path)?;
        let modified_ns = match metadata.modified()?.duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i128,
            Err(e) => -(e.duration().as_nanos() as i128),
        };
        Ok(Self {
            path: path.to_owned(),
            size: metadata.len(),
            modified_ns,
        })
    }

    fn current(&self) -> bool {
        Self::read(&self.path)
            .is_ok_and(|s| s.size == self.size && s.modified_ns == self.modified_ns)
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Measurement {
    stems: Vec<Stem>,
    pub db: f64,
    pub peak: f64,
}

impl Measurement {
    fn current(&self) -> bool {
        self.stems.iter().all(Stem::current)
    }
}

#[derive(Default)]
pub(super) struct Cache {
    file: Option<PathBuf>,
    entries: RwLock<HashMap<PathBuf, Arc<Measurement>>>,
}

static CACHE: OnceLock<Cache> = OnceLock::new();

pub(super) fn shared() -> &'static Cache {
    CACHE.get_or_init(|| {
        let path = &crate::assets::locations().cache.bytes;
        if !path.is_empty()
            && let Ok(dir) = crate::library::native_path(path)
        {
            return Cache::load(&dir.join("loudness.json"));
        }
        Cache::default()
    })
}

pub(in crate::playback) fn gain(filename: &[u8]) -> Option<f32> {
    let cache = CACHE.get()?;
    let path = dunce::canonicalize(crate::library::native_path(filename).ok()?).ok()?;
    cache.factor(&path)
}

impl Cache {
    pub fn load(path: &Path) -> Self {
        let cache = Self {
            file: Some(path.to_owned()),
            ..Self::default()
        };
        let rows = fs::read(path).and_then(|bytes| {
            serde_json::from_slice::<Vec<Measurement>>(&bytes).map_err(io::Error::from)
        });
        match rows {
            Ok(rows) => {
                for row in rows {
                    if row.peak >= 0. && row.stems.iter().all(|s| s.path.is_absolute()) {
                        cache.insert(row, &[]);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => warn(format!("Cannot load {}: {e}", path.display())),
        }
        cache
    }

    pub fn save(&self) {
        let Some(path) = &self.file else { return };
        // Snapshot each group once, releasing the reader lock before disk I/O.
        let groups: Vec<_> = self
            .entries
            .read()
            .unwrap()
            .iter()
            .filter(|(path, m)| m.stems[0].path == **path)
            .map(|(_, m)| Arc::clone(m))
            .collect();
        if let Err(error) = crate::output::replace_cache(path, |out| {
            let mut json = serde_json::Serializer::new(out);
            serde::Serializer::collect_seq(&mut json, groups.iter().map(Arc::as_ref))?;
            Ok(())
        }) {
            warn(format!("Cannot save {}: {error}", path.display()));
        }
    }

    // Successfully tagged files now carry the gain themselves. Keep that
    // same gain for any read-only or unsupported stems in the mix.
    pub fn insert(&self, mut measurement: Measurement, tagged: &[&Path]) {
        let mut entries = self.entries.write().unwrap();
        for stem in &measurement.stems {
            if let Some(old) = entries.remove(&stem.path) {
                for other in &old.stems {
                    entries.remove(&other.path);
                }
            }
        }
        measurement
            .stems
            .retain(|s| !tagged.contains(&s.path.as_path()));
        let measurement = Arc::new(measurement);
        for stem in &measurement.stems {
            entries.insert(stem.path.clone(), Arc::clone(&measurement));
        }
    }

    fn get(&self, path: &Path) -> Option<Arc<Measurement>> {
        let m = self.entries.read().unwrap().get(path).cloned()?;
        m.current().then_some(m)
    }

    pub fn factor(&self, path: &Path) -> Option<f32> {
        let m = self.get(path)?;
        let gain = decoder::limited_gain(GainSource::Replay, m.db, m.peak);
        (gain.source != GainSource::NoneFound).then_some(gain.factor as f32)
    }

    pub fn matching(&self, paths: &[PathBuf]) -> Option<Arc<Measurement>> {
        let m = self.get(paths.first()?)?;
        m.stems.iter().map(|s| &s.path).eq(paths).then_some(m)
    }

    pub fn measure(&self, stems: Vec<Stem>, stop: &DecoderStop) -> Option<(Measurement, bool)> {
        let first = &stems.first()?.path;
        // A chart can contain both tagged and untagged audio. Check for a
        // cached measurement of the untagged subset before decoding it.
        if let Some(m) = self.get(first)
            && m.stems == stems
        {
            return Some((
                Measurement {
                    stems,
                    db: m.db,
                    peak: m.peak,
                },
                false,
            ));
        }
        let files = stems.iter().map(|s| s.path.as_path());
        let (db, peak) = reader::measure(files, stop)
            .inspect_err(|error| {
                if active(stop) {
                    warn(format!("Cannot measure {}: {error}", first.display()));
                }
            })
            .ok()?;
        let measured = Measurement { stems, db, peak };
        (active(stop) && measured.current()).then_some((measured, true))
    }
}
