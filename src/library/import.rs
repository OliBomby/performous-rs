//! Two-phase import for the live song. The reader supplies decoded chart text,
//! locale-specific labels and file discovery between the two passes.
use super::{
    Adjustment,
    types::{Chart, LoadStatus},
};
use crate::charts::{
    self,
    parts::{BOTH, LEAD, SECOND},
    types::{Lyrics, Metadata, Voice},
};

impl Chart {
    fn check_title(&self) -> Result<(), String> {
        if self.info.title.is_empty() || self.info.artist.is_empty() {
            Err("Required header fields missing".into())
        } else {
            Ok(())
        }
    }

    pub(crate) fn read_ini(
        &mut self,
        text: &str,
        root: &[u8],
        line: &mut u32,
    ) -> Result<(), String> {
        self.vocals.tracks.clear();
        self.band.parts.clear();
        let mut meta = charts::ini_header(text, line)?;
        self.import_metadata(root, &mut meta)
            .map_err(|e| e.to_string())?;
        self.check_title()
    }

    pub fn read_sm(&mut self, text: &str, root: &[u8], line: &mut u32) -> Result<(), String> {
        let full = self.status == LoadStatus::Header;
        let mut dance = charts::stepmania(text, line, &self.timeline.tempos, full)?;
        if !full {
            self.import_metadata(root, &mut dance.meta)
                .map_err(|e| e.to_string())?;
        }
        self.check_title()?;
        self.timeline.tempos = dance.tempos;
        self.dance = charts::dance_tracks(dance.tracks, dance.stops);
        if full {
            self.timeline.append_beats(dance.beats);
            self.status = LoadStatus::Full;
        } else {
            self.drop_notes();
        }
        Ok(())
    }

    fn import_part(
        &mut self,
        index: usize,
        mut voice: Voice,
        changes: &mut Vec<Adjustment>,
    ) -> Result<(), &'static str> {
        let summary = self
            .vocals
            .at_index(index)
            .import_voice(&mut voice, &self.timeline.tempos)?;
        if summary.shift != 0. || !summary.corrections.is_empty() {
            changes.push(Adjustment {
                summary,
                low: voice.low,
            });
        }
        Ok(())
    }

    pub fn read_xml_header(&mut self, xml: &str, together: &str) -> Result<(), String> {
        let header = charts::xml_header(xml, together)?;
        self.info.artist = header.artist;
        self.info.title = header.title;
        self.timeline.initial_bpm(header.bpm, 0.)?;
        self.vocals.xml_singers(header.singers);
        Ok(())
    }

    pub fn read_xml_notes(
        &mut self,
        xml: &str,
        changes: &mut Vec<Adjustment>,
    ) -> Result<(), String> {
        let (singers, mut tracks) = charts::xml_score(
            xml,
            &self.timeline.tempos,
            &self.info.artist,
            &crate::settings::translate("Together"),
        )?;
        self.vocals.xml_singers(singers);
        let count = self.vocals.tracks.len();
        let joint = self.vocals.find("Together");
        if joint < count && tracks.get(joint).is_none_or(|t| t.voice.notes.is_empty()) {
            // Normalization consumes the original syllables, so combine first.
            let combined = charts::together(&tracks);
            if let Some(track) = tracks.get_mut(joint) {
                track.voice = combined;
            } else {
                self.import_part(joint, combined, changes)?;
            }
        }
        for (i, track) in tracks.into_iter().enumerate() {
            self.import_part(i, track.voice, changes)?;
            self.timeline.sections.extend(track.sections);
        }
        self.status = LoadStatus::Full;
        Ok(())
    }

    pub fn read_txt_header(
        &mut self,
        text: &str,
        root: &[u8],
        line: &mut u32,
        turkic: bool,
    ) -> Result<Metadata, String> {
        let full = self.status == LoadStatus::Header;
        let mut meta = charts::txt_header(text, line, full, turkic)?;
        self.vocals.txt_singers(&meta, full);
        if !full {
            self.import_metadata(root, &mut meta)
                .map_err(|e| e.to_string())?;
            self.check_title()?;
        }
        Ok(meta)
    }

    pub fn read_txt_notes(
        &mut self,
        text: &str,
        meta: &Metadata,
        line: &mut u32,
    ) -> Result<Lyrics, String> {
        let body = text.get(meta.body..).ok_or("Invalid song body offset")?;
        let mut lyrics = charts::ultrastar(body, line, meta.bpm, meta.gap, meta.relative)?;
        self.timeline.tempos = std::mem::take(&mut lyrics.tempos);
        for warning in &lyrics.warnings {
            self.add_warning(warning);
        }
        Ok(lyrics)
    }

    fn txt_part(
        &mut self,
        name: &str,
        voice: Voice,
        changes: &mut Vec<Adjustment>,
    ) -> Result<(), &'static str> {
        if voice.notes.is_empty() {
            self.vocals.erase(name);
            return Ok(());
        }
        self.import_part(self.vocals.resolve(name), voice, changes)
    }

    pub fn install_lyrics(
        &mut self,
        lyrics: Lyrics,
        changes: &mut Vec<Adjustment>,
    ) -> Result<(), &'static str> {
        self.txt_part(LEAD, lyrics.lead, changes)?;
        self.txt_part(SECOND, lyrics.second, changes)?;
        if self.vocals.tracks.len() > 1 {
            self.vocals.duet();
            self.txt_part(BOTH, lyrics.duet, changes)?;
        }
        self.status = LoadStatus::Full;
        Ok(())
    }
}
