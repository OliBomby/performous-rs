//! Live singer tracks use the chart identifiers as keys. The displayed
//! singer names can differ from those keys in both TXT and XML songs.
use super::types::{Metadata, Singer, Summary, Tempo, VocalLine, VocalPart, VocalParts, Voice};

pub(crate) const LEAD: &str = "Vocals";
pub(crate) const SECOND: &str = "Duet singer";
pub(crate) const TOGETHER: &str = "Together";
pub(crate) const BOTH: &str = "Both singers";

pub fn vocal_part(id: &str, name: &str) -> VocalPart {
    VocalPart {
        id: id.into(),
        name: name.into(),
        line: VocalLine::default(),
        low: f32::MAX,
        high: f32::MIN_POSITIVE,
        begin: f64::NAN,
        end: f64::NAN,
        factor: 0.0,
        tuning: 440.0,
    }
}

pub fn vocal_parts(count: usize) -> VocalParts {
    let mut tracks: Vec<_> = (0..count)
        .map(|index| {
            let id = format!("DummyTrack{index}");
            vocal_part(&id, &id)
        })
        .collect();
    // Cached ids are sorted as strings, including for double-digit indices.
    tracks.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    VocalParts {
        tracks,
        fallback: vocal_part("", LEAD),
    }
}

impl VocalPart {
    pub(crate) fn import_voice(
        &mut self,
        voice: &mut Voice,
        tempos: &[Tempo],
    ) -> Result<Summary, &'static str> {
        let result = voice.normalize(tempos)?;
        self.low = voice.low;
        self.high = voice.high;
        self.begin = result.begin;
        self.end = result.end;
        self.factor = result.factor;
        self.line = voice.take_line();
        Ok(result)
    }
}

impl VocalParts {
    pub(crate) fn txt_singers(&mut self, meta: &Metadata, full: bool) {
        if full {
            self.tracks.clear();
        }
        let singer = |id: &str, name: &str| vocal_part(id, if name.is_empty() { id } else { name });
        self.insert(singer(LEAD, &meta.first));
        if full || !meta.second.is_empty() {
            self.insert(singer(SECOND, &meta.second));
        }
    }

    pub fn duet(&mut self) {
        let name = format!("{} & {}", self.named(LEAD).name, self.named(SECOND).name);
        self.insert(vocal_part(BOTH, &name));
    }

    pub(crate) fn xml_singers(&mut self, singers: &[Singer]) {
        self.tracks.clear();
        for singer in singers {
            self.insert(vocal_part(&singer.id, &singer.name));
        }
    }

    fn locate(&self, id: &str) -> Result<usize, usize> {
        self.tracks
            .binary_search_by(|track| track.id.as_str().cmp(id))
    }

    pub fn insert(&mut self, track: VocalPart) {
        match self.locate(&track.id) {
            Ok(index) => self.tracks[index] = track,
            Err(index) => self.tracks.insert(index, track),
        }
    }

    pub fn erase(&mut self, id: &str) {
        if let Ok(index) = self.locate(id) {
            self.tracks.remove(index);
        }
    }

    pub fn find(&self, id: &str) -> usize {
        self.locate(id).unwrap_or(self.tracks.len())
    }

    pub fn resolve(&self, id: &str) -> usize {
        self.locate(id).or_else(|_| self.locate(LEAD)).unwrap_or(0)
    }

    pub fn named(&self, id: &str) -> &VocalPart {
        self.tracks.get(self.resolve(id)).unwrap_or(&self.fallback)
    }

    pub(crate) fn track(&self, index: usize) -> &VocalPart {
        self.tracks.get(index).unwrap_or(&self.fallback)
    }

    pub fn at_index(&mut self, index: usize) -> &mut VocalPart {
        self.tracks.get_mut(index).unwrap_or(&mut self.fallback)
    }

    pub fn drop_notes(&mut self) {
        // Keep singer names and ranges available to the song browser.
        for track in &mut self.tracks {
            track.line = VocalLine::default();
        }
    }
}
