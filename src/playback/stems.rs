//! Open and mix nonempty stems in chart order.
use super::{AudioReader, Music, music};
use crate::{
    library::{native_path, types::Music as Files},
    logging::{
        self,
        types::{Level, System},
    },
};
use std::io;

pub(super) const CAPACITY: usize = 4_320_256;

pub(super) fn open_audio(path: &[u8], rate: u32) -> io::Result<AudioReader> {
    AudioReader::open(path, CAPACITY, rate)
}

fn open_stems<T>(
    files: &Files,
    mut open: impl FnMut(&[u8]) -> io::Result<T>,
) -> io::Result<Vec<(&str, T)>> {
    files
        .stems
        .iter()
        .filter(|s| !s.file.is_empty())
        .map(|s| Ok((s.name.as_str(), open(&s.file)?)))
        .collect()
}

// The diagnostic uses the same bytes as the decoder, even for filenames
// that cannot be represented in the Windows system code page.
fn description(files: &Files, song: &Music) -> Vec<u8> {
    let mut text = b"audio/debug: playMusic(".to_vec();
    for stem in &files.stems {
        text.extend_from_slice(stem.name.as_bytes());
        text.push(b'=');
        if let Ok(path) = native_path(&stem.file)
            && let Some(file) = path.file_name()
        {
            text.extend_from_slice(file.as_encoded_bytes());
        }
        if files.stems.len() > 1 {
            text.extend_from_slice(b", ");
        }
    }
    text.extend_from_slice(format!(") -> {song:p}").as_bytes());
    text
}

#[derive(Clone, Copy)]
pub(crate) enum PlaybackMode {
    Preview,
    Stage { mute_vocals: bool },
}

// A full mix and an instrumental are alternatives. Prefer the latter
// when vocals are separate, so they can be muted independently.
pub(crate) fn inactive_backing(files: &Files, mute_vocals: bool) -> Option<&'static str> {
    if files.track("Instrumental").is_empty() || files.backing_audio().is_empty() {
        None
    } else if mute_vocals || !files.track("Vocals").is_empty() {
        Some("background")
    } else {
        Some("Instrumental")
    }
}

pub(crate) fn read_music(
    files: &Files,
    rate: u32,
    mode: PlaybackMode,
    suppress: bool,
    fade: f64,
    start: f64,
) -> io::Result<Box<Music>> {
    let (preview, mute) = match mode {
        PlaybackMode::Preview => (true, false),
        PlaybackMode::Stage { mute_vocals } => (false, mute_vocals),
    };
    let mut song = music(rate, preview, suppress, fade, start);
    for (name, reader) in open_stems(files, |file| open_audio(file, rate))? {
        song.attach_file(name.to_owned(), reader);
    }
    // Set gains before the first block. Keep all decoders available for
    // duration, beat analysis and live changes to the vocal setting.
    if let Some(name) = inactive_backing(files, mute) {
        song.mixer.track_level(name, 0.);
    }
    if mute {
        song.mixer.track_level("Vocals", 0.);
    }
    if !preview {
        song.load_alternates(files, rate);
    }
    logging::record(System::Audio, Level::Debug, &description(files, &song));
    Ok(song)
}

impl super::Output {
    pub fn play_files(
        &self,
        files: &Files,
        preview: bool,
        suppress: bool,
        fade: f64,
        start: f64,
    ) -> io::Result<()> {
        self.play_music(read_music(
            files,
            super::MIX_RATE,
            if preview {
                PlaybackMode::Preview
            } else {
                PlaybackMode::Stage { mute_vocals: false }
            },
            suppress,
            fade,
            start,
        )?);
        Ok(())
    }

    pub(crate) fn play_file(
        &self,
        file: &[u8],
        preview: bool,
        suppress: bool,
        fade: f64,
        start: f64,
    ) -> io::Result<()> {
        let mut files = Files::default();
        files.set_track("MAIN", file);
        self.play_files(&files, preview, suppress, fade, start)
    }

    pub(crate) fn fade_to_silence(&self, fade: f64, suppress: bool) -> io::Result<()> {
        self.play_files(&Files::default(), false, suppress, fade, 0.)?;
        self.stop_synth();
        Ok(())
    }
}

impl crate::devices::Session {
    pub(crate) fn load_effect(&mut self, name: &str, path: &[u8]) -> io::Result<()> {
        // Open before removing the old theme's sample so a bad replacement
        // leaves the existing bank usable.
        let reader = open_audio(path, super::MIX_RATE)?;
        self.output.remove_sample(name);
        self.output.insert_effect(name.into(), reader);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Files {
        let mut files = Files::default();
        files.set_track("vocals", b"v.ogg");
        files.set_track("drums", b"");
        files.set_track("guitar", b"\xff.ogg");
        files.set_track("background", "台北.ogg".as_bytes());
        files
    }

    #[test]
    fn mixing_follows_file_order_and_skips_empty_stems() {
        let files = files();
        let mut paths = Vec::new();
        let tracks = open_stems(&files, |file| {
            paths.push(file.to_vec());
            Ok(paths.len())
        })
        .unwrap();
        assert_eq!(paths, ["台北.ogg".as_bytes(), b"\xff.ogg", b"v.ogg"]);
        assert_eq!(tracks, [("background", 1), ("guitar", 2), ("vocals", 3)]);
    }

    #[test]
    fn opening_failure_releases_prior_readers_and_stops_before_later_tracks() {
        use std::rc::Rc;
        let reader = Rc::new(());
        let mut opens = 0;
        let result = open_stems(&files(), |_| {
            opens += 1;
            if opens == 2 {
                return Err(io::Error::other("unreadable song"));
            }
            Ok(Rc::clone(&reader))
        })
        .unwrap_err();
        assert_eq!(result.to_string(), "unreadable song");
        assert_eq!(opens, 2);
        assert_eq!(Rc::strong_count(&reader), 1);
    }
}
