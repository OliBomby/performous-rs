//! Each load uses a fresh source. Only the chart survives the gap between
//! reading metadata in the library and installing the notes on the stage.
use super::{
    Adjustment,
    diagnostics::Diagnostics,
    media::Listing,
    native_path,
    types::{Chart, Format, LoadPass, LoadStatus, ParseReport, Source},
};
use crate::{charts, encoding, midi};
use std::borrow::Cow;

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn section_title(bytes: &[u8]) -> Result<String, String> {
    let title = encoding::map_case(bytes, encoding::types::Mapping::Title)?;
    Ok(title.replace('_', " "))
}

impl Chart {
    /// Reload first constructs a header just like the library scanner. An
    /// unreadable header leaves the previous performance intact. Once the new
    /// header is installed the notes pass and its warnings belong to that song.
    fn replace_header(
        &mut self,
        random_index: i32,
        load: impl FnOnce(&mut Chart) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = super::empty_chart(random_index);
        next.folder = std::mem::take(&mut self.folder);
        next.filename = std::mem::take(&mut self.filename);
        match load(&mut next) {
            Ok(()) => {
                *self = next;
                Ok(())
            }
            Err(error) => {
                self.folder = next.folder;
                self.filename = next.filename;
                Err(error)
            }
        }
    }

    pub(super) fn header_pass(&mut self, report: &mut ParseReport, listing: &mut Listing) -> Result<(), String> {
        report.platform_error = true;
        self.mtime = super::file_clock::write_time(&self.filename).map_err(message)?;
        self.load_chart(report, listing)?;
        self.refresh_keys().inspect_err(|_| report.platform_error = true)
    }

    /// Browsing tolerates failed note loads. Entering the stage reports
    /// the same failure to the caller, with the warning already on the song.
    pub(crate) fn load_song(&mut self, pass: LoadPass, ignore: bool) -> Result<(), String> {
        let mut report = ParseReport::default();
        if let Err(message) = self.update_chart(pass, &mut report) {
            if report.warn && !report.platform_error {
                self.add_warning(&message);
            }
            if !ignore {
                return Err(message);
            }
        }
        Ok(())
    }

    pub(super) fn update_chart(&mut self, pass: LoadPass, report: &mut ParseReport) -> Result<(), String> {
        match pass {
            LoadPass::Header => self.header_pass(report, &mut Listing::default()),
            LoadPass::Notes if self.status == LoadStatus::Full => Ok(()),
            LoadPass::Notes | LoadPass::Parse => self.load_chart(report, &mut Listing::default()),
            LoadPass::Reload => {
                self.replace_header(fastrand::i32(0..), |next| {
                    next.header_pass(report, &mut Listing::default())
                })
                .inspect_err(|_| report.warn = false)?;
                self.load_chart(report, &mut Listing::default())?;
                self.refresh_keys().inspect_err(|_| report.platform_error = true)
            }
        }
    }

    fn load_chart(&mut self, report: &mut ParseReport, listing: &mut Listing) -> Result<(), String> {
        let source = self.read_source(report)?;
        self.parse_song(source.format, &source.bytes, report, listing)
    }

    pub fn read_source(&mut self, report: &mut ParseReport) -> Result<Source, String> {
        *report = ParseReport {
            platform_error: false,
            line: 1,
            warn: true,
        };
        let filename = &self.filename;
        let mut bytes = charts::read_chart(filename).map_err(|error| {
            if matches!(error, charts::ReadError::Io(_)) {
                report.line = 0;
            }
            error.to_string()
        })?;
        let text = encoding::decode(&bytes, filename.as_os_str().as_encoded_bytes())?;
        let format = self.detect(&bytes, &text)?;
        // XML declares its own encoding. Preserve the original bytes until
        // we have inspected the declaration, including on the notes pass.
        if format != Format::Xml {
            match text {
                Cow::Borrowed(suffix) => {
                    let skip = bytes.len() - suffix.len();
                    if skip != 0 {
                        bytes.drain(..skip);
                    }
                }
                Cow::Owned(converted) => bytes = converted.into_bytes(),
            }
        }
        Ok(Source { format, bytes })
    }

    fn parse_song(
        &mut self,
        format: Format,
        bytes: &[u8],
        report: &mut ParseReport,
        listing: &mut Listing,
    ) -> Result<(), String> {
        let mut details = Diagnostics::default();
        // The parsers mutate the chart while resolving media under this
        // directory. Put the bytes back before emitting even failed diagnostics.
        let root = std::mem::take(&mut self.folder);
        let result = crate::cli::catch_task(std::panic::AssertUnwindSafe(|| {
            self.parse_pass(
                root.as_os_str().as_encoded_bytes(),
                format,
                bytes,
                &mut details,
                listing,
            )
        }));
        self.folder = root;
        let result = result.map_err(|error| {
            // Never play the partially parsed chart. Keep its browser identity
            // and source so a corrected file can be reloaded.
            let mut failed = super::empty_chart(self.random_index);
            failed.filename = std::mem::take(&mut self.filename);
            failed.folder = std::mem::take(&mut self.folder);
            failed.info = std::mem::take(&mut self.info);
            failed.cache = std::mem::take(&mut self.cache);
            failed.status = LoadStatus::ParserError;
            *self = failed;
            report.warn = true;
            format!("Song parser failed: {error}")
        })?;
        details.log(self);
        *report = details.status;
        result.map_err(|why| {
            if report.warn {
                why
            } else {
                format!("Caught exception={why}")
            }
        })
    }

    fn parse_pass(
        &mut self,
        root: &[u8],
        format: Format,
        bytes: &[u8],
        report: &mut Diagnostics,
        listing: &mut Listing,
    ) -> Result<(), String> {
        let full = self.status == LoadStatus::Header;
        let converted;
        let text = if format == Format::Xml
            && let Some(encoding) = crate::xml::non_utf8_encoding(bytes)
        {
            converted = encoding::read_as(bytes, encoding)?;
            &converted
        } else {
            std::str::from_utf8(bytes).map_err(message)?
        };
        if full && format != Format::Txt {
            report.files = self.discover_media(root).map_err(message)?;
            self.timeline.prepare_tempos()?;
        }
        match format {
            Format::Txt => self.txt_pass(text, root, crate::settings::turkic_case(), report, listing)?,
            Format::Sm => self.read_sm(text, root, &mut report.status.line)?,
            Format::Xml if full => self.read_xml_notes(text, &mut report.changes)?,
            Format::Xml => self.read_xml_header(text, &crate::settings::translate("Together"))?,
            Format::Ini if full => self.midi_pass(report)?,
            Format::Ini => self.read_ini(text, root, &mut report.status.line)?,
            _ => return Err("Does not look like a song file (wrong header)".into()),
        }
        if !full {
            report.files = self.discover_from(root, listing).map_err(message)?;
            if !self.midi.bytes.is_empty() {
                report.bpm = midi::read_header(self)?;
                report.read_midi = true;
            }
            self.finish_header();
        }
        Ok(())
    }

    fn txt_pass(
        &mut self,
        text: &str,
        root: &[u8],
        turkic: bool,
        report: &mut Diagnostics,
        listing: &Listing,
    ) -> Result<(), String> {
        // TXT repeats the header to recover the original BPM, GAP and
        // relative timing. Reusing the normalized timeline would shift it.
        let meta = self
            .read_txt_header(text, root, &mut report.status.line, turkic)
            .inspect_err(|why| match why.as_str() {
                "Required header fields missing" => {
                    report.status.line = 0;
                    report.status.warn = true;
                }
                "Invalid txt format, should be #key:value" => report.status.warn = true,
                _ => {}
            })?;
        if self.status != LoadStatus::Header {
            let audio = native_path(self.music.backing_audio()).map_err(message)?;
            if !listing.known_file(audio) && !audio.try_exists().map_err(message)? {
                self.status = LoadStatus::ParserError;
                report.audio_missing = true;
                report.audio_path = self.music.backing_audio().to_vec();
            }
            if meta.bpm != 0. {
                self.timeline.initial_bpm(meta.bpm, meta.gap)?;
            }
            return Ok(());
        }
        report.files = self.discover_media(root).map_err(message)?;
        let mut lyrics = self
            .read_txt_notes(text, &meta, &mut report.status.line)
            .inspect_err(|_| report.status.warn = true)?;
        report.short_notes = std::mem::take(&mut lyrics.short_notes);
        report.warnings = std::mem::take(&mut lyrics.warnings);
        report.skipped_breaks = lyrics.skipped_breaks;
        report.overlaps = lyrics.overlaps;
        self.install_lyrics(lyrics, &mut report.changes)?;
        Ok(())
    }

    fn midi_pass(&mut self, report: &mut Diagnostics) -> Result<(), String> {
        let mut notes = midi::read_notes(self)?;
        for track in &notes.file.tracks {
            let text = track
                .lyrics
                .iter()
                .map(|line| encoding::decode(&line.text, &[]).map(Cow::into_owned))
                .collect::<Result<Vec<_>, _>>()?;
            let mut voice = notes
                .file
                .voice(track, text, self.info.start)
                .inspect_err(|_| report.status.warn = true)?;
            let mut vocal = charts::vocal_part(&track.name, &track.name);
            let summary = vocal
                .import_voice(&mut voice, &self.timeline.tempos)
                .inspect_err(|_| report.status.warn = true)?;
            if summary.shift != 0. || !summary.corrections.is_empty() {
                report.changes.push(Adjustment {
                    summary,
                    low: voice.low,
                });
            }
            self.vocals.insert(vocal);
        }
        report.reversed = notes.finish_instruments(self);
        for section in notes.file.sections {
            let name = section_title(&section.name)?;
            self.timeline.sections.push(charts::types::Section {
                begin: section.begin,
                name,
            });
        }
        self.status = LoadStatus::Full;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::empty_chart;

    #[test]
    fn txt_errors_distinguish_missing_fields_from_malformed_headers() {
        let mut chart = empty_chart(0);
        let mut report = Diagnostics::default();
        let err = chart
            .txt_pass(
                "#TITLE:Missing artist\n#BPM:120\n",
                b"",
                false,
                &mut report,
                &Listing::default(),
            )
            .unwrap_err();
        assert_eq!(err, "Required header fields missing");
        assert!(report.status.warn);
        assert_eq!(report.status.line, 0);
        let mut report = Diagnostics::default();
        let err = chart
            .txt_pass("#TITLE:Song\n#ARTIST\n", b"", false, &mut report, &Listing::default())
            .unwrap_err();
        assert_eq!(err, "Invalid txt format, should be #key:value");
        assert!(report.status.warn);
        assert_eq!(report.status.line, 2);
    }
}

#[cfg(test)]
mod reload_tests {
    use crate::library::{empty_chart, types::LoadStatus};

    #[test]
    fn header_commit_is_the_boundary_for_reload_failures() {
        let mut song = empty_chart(11);
        song.folder = "folder".into();
        song.filename = "folder/entry.txt".into();
        let file = song.filename_bytes().as_ptr();
        song.status = LoadStatus::Full;
        song.set_broken(true);
        song.info.title = "Original".into();
        song.warnings = "previous".into();
        song.timeline.beats.push(1.);
        let failure = song.replace_header(12, |chart| {
            assert_eq!(chart.filename_bytes(), b"folder/entry.txt");
            chart.info.title = "partial".into();
            chart.add_warning("aborted");
            Err("invalid header".into())
        });
        assert_eq!(failure.unwrap_err(), "invalid header");
        assert_eq!(song.filename_bytes().as_ptr(), file);
        assert_eq!(song.info.title, "Original");
        assert_eq!(song.warnings, "previous");
        assert_eq!(song.timeline.beats, [1.]);
        assert_eq!(song.status, LoadStatus::Full);
        assert_eq!(song.random_index, 11);
        assert!(song.is_broken());
        song.replace_header(13, |chart| {
            assert_eq!(chart.folder_bytes(), b"folder");
            assert_eq!(chart.filename_bytes().as_ptr(), file);
            chart.info.title = "Replacement".into();
            chart.finish_header();
            Ok(())
        })
        .unwrap();
        assert_eq!(song.filename_bytes().as_ptr(), file);
        assert_eq!(song.status, LoadStatus::Header);
        assert_eq!(song.info.title, "Replacement");
        assert!(song.warnings.is_empty());
        assert!(song.timeline.beats.is_empty());
        assert_eq!(song.random_index, 13);
        assert!(!song.is_broken());
    }
}
