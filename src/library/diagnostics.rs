//! Parser messages use the same path spelling and numeric precision as
//! the desktop. Keep paths as bytes, including names outside UTF-8.
use super::types::{Chart, Discovery, ParseReport};
use crate::assets;
use crate::charts::types::Summary;
use crate::logging::{
    self,
    types::{Level, System},
};
use crate::number::Decimal;
use std::{cell::OnceCell, io::Write};

pub(super) const CONTINUE: &str = "             └---";

pub struct Adjustment {
    pub summary: Summary,
    pub low: f32,
}

#[derive(Default)]
pub(super) struct Diagnostics {
    pub(super) status: ParseReport,
    pub(super) audio_missing: bool,
    pub(super) audio_path: Vec<u8>,
    pub(super) files: Discovery,
    pub(super) read_midi: bool,
    pub(super) bpm: f64,
    pub(super) reversed: u32,
    pub(super) short_notes: Vec<u32>,
    pub(super) warnings: Vec<String>,
    pub(super) skipped_breaks: u32,
    pub(super) overlaps: u32,
    pub(super) changes: Vec<Adjustment>,
}

// Path::file_name normalizes a terminal "." or separator. The parser
// reports the final lexical component, including an empty filename.
fn basename_bytes(path: &[u8]) -> &[u8] {
    #[cfg(all(windows, target_env = "gnu"))]
    let path = match std::str::from_utf8(path) {
        #[cfg(not(performous_libcxx))]
        Ok(text) => &path[crate::platform::paths::drive_len(text)..],
        #[cfg(performous_libcxx)]
        Ok(text) => &path[crate::platform::paths::libcxx_root(text)..],
        Err(_) => path,
    };
    #[cfg(all(windows, not(target_env = "gnu")))]
    let path = match super::native_path(path)
        .ok()
        .and_then(|p| p.components().next())
    {
        Some(std::path::Component::Prefix(prefix)) => &path[prefix.as_os_str().len()..],
        _ => path,
    };
    path.rsplit(|&b| std::path::is_separator(char::from(b)))
        .next()
        .unwrap_or_default()
}

fn asset_label(paths: &assets::types::SystemPaths, path: &[u8], basename: bool) -> Vec<u8> {
    let label = if basename {
        paths.label_bytes(basename_bytes(path))
    } else {
        assets::narrow(assets::types::Name {
            bytes: path.to_vec(),
        })
    };
    label.unwrap_or_else(|_| path.to_vec())
}

impl Diagnostics {
    pub(super) fn log(&self, chart: &Chart) {
        self.emit(
            chart,
            || {
                assets::locations()
                    .label_bytes(chart.filename_bytes())
                    .unwrap_or_else(|_| chart.filename_bytes().to_vec())
            },
            |path, basename| asset_label(assets::locations(), path, basename),
            |level, bytes| logging::record(System::SongParser, level, bytes),
        );
    }

    fn emit(
        &self,
        chart: &Chart,
        filename: impl Fn() -> Vec<u8>,
        asset: impl Fn(&[u8], bool) -> Vec<u8>,
        mut log: impl FnMut(Level, &[u8]),
    ) {
        // Canonicalization can touch the disk. Most charts need no messages.
        let name = OnceCell::new();
        let file = || name.get_or_init(&filename).as_slice();
        let heading = || {
            let mut line = format!(
                "SongParser, processing song={} - {}(",
                chart.info.artist, chart.info.title
            )
            .into_bytes();
            line.extend_from_slice(file());
            line.extend_from_slice(b").");
            line
        };
        let txt = |suffix: &[u8]| [b"TXT Parser (", file(), suffix].concat();

        if self.audio_missing {
            let mut line = txt(b") -- Required song file is not available at path=");
            line.extend_from_slice(&asset(&self.audio_path, false));
            log(Level::Error, &line);
        }
        if self.files.scanned {
            for (files, earlier, caption, level) in [
                (&self.files.missing, &[][..], "Missing files", Level::Notice),
                (
                    &self.files.found,
                    self.files.earlier.as_slice(),
                    "Autodetected files",
                    Level::Debug,
                ),
            ] {
                if files.is_empty() {
                    continue;
                }
                let mut line = heading();
                write!(line, "\n  {CONTINUE}{caption}:").unwrap();
                for entry in files.iter().flat_map(|winner| {
                    earlier
                        .iter()
                        .filter(|a| a.slot == winner.slot)
                        .chain([winner])
                }) {
                    write!(line, "\n    {CONTINUE}").unwrap();
                    line.extend_from_slice(&asset(&entry.file, true));
                }
                log(level, &line);
            }
        }
        if self.read_midi {
            log(
                Level::Debug,
                format!("MIDI Parser --  Got a BPM: {}", Decimal(self.bpm)).as_bytes(),
            );
        }
        for n in &self.short_notes {
            log(
                Level::Info,
                &txt(format!(", line {n}) -- Notes must have positive durations.").as_bytes()),
            );
        }
        for warning in &self.warnings {
            log(Level::Notice, &txt(format!(") -- {warning}.").as_bytes()));
        }
        for (count, suffix) in [
            (
                self.skipped_breaks,
                ") -- Phrase formed by a single syllable is most likely our fault, We'll skip the break.",
            ),
            (
                self.overlaps,
                ") -- Will try to fix overlap (most likely between both singers) with a linebreak.",
            ),
        ] {
            if count > 0 {
                let line = txt(suffix.as_bytes());
                for _ in 0..count {
                    log(Level::Info, &line);
                }
            }
        }
        for adjustment in &self.changes {
            let summary = &adjustment.summary;
            if summary.corrections.is_empty() && summary.shift == 0. {
                continue;
            }
            let mut line = heading();
            for c in &summary.corrections {
                write!(
                    line,
                    "Overlapping notes=({}, {}). After changing duration, end={}, length={}",
                    c.first,
                    c.second,
                    Decimal(c.end),
                    Decimal(c.length)
                )
                .unwrap();
                if c.join {
                    write!(
                        line,
                        "\n{CONTINUE}Resulting note too short, will combine them instead."
                    )
                    .unwrap();
                }
            }
            if summary.shift != 0. {
                write!(line, "\n{CONTINUE}Negative notes found, minimum pitch={}. Will transpose the entire song by {} octaves to compensate.",
                    Decimal(adjustment.low - summary.shift), Decimal(summary.shift / 12.)).unwrap();
            }
            log(Level::Debug, &line);
        }
        if self.reversed != 0 {
            let mut line = format!(
                "MIDI Parser -- Skipping {} reversed notes in ",
                self.reversed
            )
            .into_bytes();
            line.extend_from_slice(&asset(&chart.midi.bytes, false));
            log(Level::Notice, &line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        charts::types::Correction,
        library::{empty_chart, types::Asset},
    };

    #[test]
    fn asset_labels_preserve_lexical_filenames_and_empty_components() {
        let paths = assets::types::SystemPaths {
            base: std::env::current_dir().unwrap(),
            ..Default::default()
        };
        let asset_label = |path: &[u8], basename| asset_label(&paths, path, basename);
        assert_eq!(asset_label(b"album/cover.jpg", true), b"cover.jpg");
        assert_eq!(asset_label(b"album/.", true), b".");
        assert_eq!(asset_label(b"album/..", true), b"..");
        assert_eq!(asset_label(b"album/", true), b"<blank>");
        assert_eq!(
            asset_label(b"album/../song.ogg", false),
            b"album/../song.ogg"
        );
        #[cfg(unix)]
        assert_eq!(asset_label(b"album/\xff.jpg", true), b"\xff.jpg");
        #[cfg(windows)]
        assert_eq!(asset_label(br"C:cover.jpg", true), b"cover.jpg");
        #[cfg(all(windows, target_env = "gnu"))]
        {
            #[cfg(not(performous_libcxx))]
            assert_eq!(basename_bytes("Å:cover.jpg".as_bytes()), b"cover.jpg");
            #[cfg(performous_libcxx)]
            assert_eq!(
                basename_bytes("Å:cover.jpg".as_bytes()),
                "Å:cover.jpg".as_bytes()
            );
            assert_eq!(basename_bytes(br"\\server\share"), b"share");
        }
    }

    #[test]
    fn successful_scan_does_not_format_paths() {
        Diagnostics::default().emit(
            &empty_chart(0),
            || panic!(),
            |_, _| panic!(),
            |_, _| panic!(),
        );
    }

    #[test]
    fn autodetection_lists_every_match_and_leaves_earlier_files_for_fallbacks() {
        use crate::library::{discover, types::MediaPath};
        let root =
            std::env::temp_dir().join(format!("performous-candidates-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for file in ["album.png", "banner.jpg", "z-cover.png", "a.avi", "b.mp4"] {
            std::fs::write(root.join(file), []).unwrap();
        }
        let mut fields = std::array::from_fn::<_, 17, _>(|_| MediaPath { bytes: &[] });
        let missing = root.join("missing.mid");
        fields[3].bytes = missing.as_os_str().as_encoded_bytes();
        let files = discover(root.as_os_str().as_encoded_bytes(), &fields).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(files.found.len(), 3);
        assert!(files.found[0].file.ends_with(b"z-cover.png"));
        assert!(files.found[1].file.ends_with(b"banner.jpg"));
        assert!(files.found[2].file.ends_with(b"b.mp4"));
        let report = Diagnostics {
            files,
            ..Default::default()
        };
        let mut names = Vec::new();
        report.emit(
            &empty_chart(0),
            Vec::new,
            |p, _| basename_bytes(p).to_vec(),
            |_, line| {
                let text = std::str::from_utf8(line).unwrap();
                names.extend(
                    text.lines()
                        .skip(2)
                        .map(|name| name.trim_start().strip_prefix("└---").unwrap().to_owned()),
                );
            },
        );
        assert_eq!(
            names,
            [
                "missing.mid",
                "missing.mid",
                "album.png",
                "banner.jpg",
                "z-cover.png",
                "album.png",
                "banner.jpg",
                "a.avi",
                "b.mp4"
            ]
        );
    }

    #[test]
    fn report_preserves_native_bytes_severity_and_diagnostic_order() {
        let mut chart = empty_chart(0);
        chart.info.artist = "artist".into();
        chart.info.title = "title".into();
        chart.midi.bytes = b"notes.mid".to_vec();
        let mut report = Diagnostics {
            audio_missing: true,
            audio_path: b"missing.ogg".to_vec(),
            read_midi: true,
            bpm: 125.,
            short_notes: vec![13],
            warnings: vec!["check timing".into()],
            skipped_breaks: 2,
            overlaps: 1,
            reversed: 3,
            changes: vec![Adjustment {
                low: 10.,
                summary: Summary {
                    shift: 12.,
                    corrections: vec![Correction {
                        first: "A".into(),
                        second: "B".into(),
                        end: 1.,
                        length: 0.,
                        join: true,
                    }],
                    ..Default::default()
                },
            }],
            ..Default::default()
        };
        report.files.scanned = true;
        report.files.missing.push(Asset {
            slot: 0,
            file: b"bad.avi".to_vec(),
        });
        report.files.found.push(Asset {
            slot: 0,
            file: b"video.avi".to_vec(),
        });
        let mut lines = Vec::new();
        let calls = std::cell::Cell::new(0);
        report.emit(
            &chart,
            || {
                calls.set(calls.get() + 1);
                b"song\xff".to_vec()
            },
            |path, basename| {
                assert_eq!(basename, path.ends_with(b".avi"));
                path.to_vec()
            },
            |level, bytes| lines.push((level, bytes.to_vec())),
        );
        assert_eq!(calls.get(), 1);
        use Level as L;
        assert_eq!(
            lines.iter().map(|l| l.0).collect::<Vec<_>>(),
            [
                L::Error,
                L::Notice,
                L::Debug,
                L::Debug,
                L::Info,
                L::Notice,
                L::Info,
                L::Info,
                L::Info,
                L::Debug,
                L::Notice
            ]
        );
        assert_eq!(
            lines[0].1,
            b"TXT Parser (song\xff) -- Required song file is not available at path=missing.ogg"
        );
        assert!(
            lines[1]
                .1
                .ends_with("Missing files:\n                 └---bad.avi".as_bytes())
        );
        assert!(lines[2].1.ends_with(b"video.avi"));
        assert_eq!(lines[3].1, b"MIDI Parser --  Got a BPM: 125");
        assert_eq!(
            lines[4].1,
            b"TXT Parser (song\xff, line 13) -- Notes must have positive durations."
        );
        assert_eq!(lines[6], lines[7]);
        assert!(lines[9].1.starts_with(
            b"SongParser, processing song=artist - title(song\xff).Overlapping notes=(A, B)."
        ));
        assert!(lines[9].1.ends_with(
            b"minimum pitch=-2. Will transpose the entire song by 1 octaves to compensate."
        ));
        assert_eq!(
            lines[10].1,
            b"MIDI Parser -- Skipping 3 reversed notes in notes.mid"
        );
    }
}
