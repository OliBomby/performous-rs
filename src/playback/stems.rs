//! Decoder creation follows the file map. The mixer adds floats in the
//! platform's native hash iteration order, which can differ from file order.
use super::{AudioReader, Music, audio_reader, music};
use crate::{
    library::{ffi::Music as Files, native_path},
    logging::{
        self,
        ffi::{Level, System},
    },
};
use std::io;

pub(super) const CAPACITY: usize = 4_320_256;

pub(super) fn open_audio(path: &[u8], rate: u32) -> io::Result<Box<AudioReader>> {
    audio_reader(path, CAPACITY, rate)
}

fn open_stems<'a, T>(
    files: &'a Files,
    order: &[usize],
    mut open: impl FnMut(&[u8]) -> io::Result<T>,
) -> io::Result<Vec<(&'a str, T)>> {
    let bad_order = || io::Error::new(io::ErrorKind::InvalidInput, "Invalid stem order");
    if files.stems.iter().filter(|s| !s.file.is_empty()).count() != order.len() {
        return Err(bad_order());
    }
    let mut tracks = Vec::with_capacity(files.stems.len());
    for stem in &files.stems {
        tracks.push(if stem.file.is_empty() {
            None
        } else {
            Some((stem.name.as_str(), open(&stem.file)?))
        });
    }
    order
        .iter()
        .map(|&index| {
            tracks
                .get_mut(index)
                .and_then(Option::take)
                .ok_or_else(bad_order)
        })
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

pub(crate) fn read_music(
    files: &Files,
    rate: u32,
    preview: bool,
    suppress: bool,
    fade: f64,
    start: f64,
) -> io::Result<Box<Music>> {
    let order = super::order::stems(files).map_err(io::Error::other)?;
    let mut song = music(rate, preview, suppress, fade, start);
    for (name, reader) in open_stems(files, &order, |file| open_audio(file, rate))? {
        song.attach(name.to_owned(), reader);
    }
    logging::record(System::AUDIO, Level::Debug, &description(files, &song));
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
            preview,
            suppress,
            fade,
            start,
        )?);
        Ok(())
    }

    pub fn play_file(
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

    pub fn fade_to_silence(&self, fade: f64, suppress: bool) -> io::Result<()> {
        self.play_files(&Files::default(), false, suppress, fade, 0.)?;
        self.stop_synth();
        Ok(())
    }
}

impl crate::devices::Session {
    pub fn load_effect(&mut self, name: &str, path: &[u8]) -> io::Result<()> {
        // Open first even for duplicates. In particular a bad replacement
        // still reports the decoder error without changing the existing bank.
        let reader = open_audio(path, super::MIX_RATE)?;
        let order = self.sample_order.insert(name).map_err(io::Error::other)?;
        if !order.is_empty() {
            self.output.insert_effect(name.into(), reader, &order);
        }
        Ok(())
    }

    pub fn unload_effect(&mut self, name: &str) -> Result<(), cxx::Exception> {
        self.output.remove_sample(name);
        self.sample_order.erase(name)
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
    fn decoder_open_order_and_mix_order_are_independent() {
        let files = files();
        let mut paths = Vec::new();
        let tracks = open_stems(&files, &[3, 0, 2], |file| {
            paths.push(file.to_vec());
            Ok(paths.len())
        })
        .unwrap();
        assert_eq!(paths, ["台北.ogg".as_bytes(), b"\xff.ogg", b"v.ogg"]);
        assert_eq!(tracks, [("vocals", 3), ("background", 1), ("guitar", 2)]);
        for invalid in [&[0, 1, 2][..], &[0, 2], &[0, 2, 4], &[0, 2, 2]] {
            assert!(open_stems(&files, invalid, |_| Ok(())).is_err());
        }
    }

    #[test]
    fn opening_failure_releases_prior_readers_and_stops_before_later_tracks() {
        use std::rc::Rc;
        let reader = Rc::new(());
        let mut opens = 0;
        let result = open_stems(&files(), &[3, 0, 2], |_| {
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

    #[test]
    fn empty_files_do_not_change_the_order_of_mixed_stems() {
        let mut files = Files::default();
        for name in ["drums", "guitar", "vocals", "bass", "keyboard"] {
            files.set_track(name, name.as_bytes());
        }
        let before = super::super::order::stems(&files).unwrap();
        let names = |files: &Files, indices: &[usize]| {
            indices
                .iter()
                .map(|&i| files.stems[i].name.clone())
                .collect::<Vec<_>>()
        };
        let original = names(&files, &before);
        assert_eq!(original.len(), 5);
        files.stems.insert(
            1,
            crate::library::ffi::Stem {
                name: "blank".into(),
                file: Vec::new(),
            },
        );
        let after = super::super::order::stems(&files).unwrap();
        assert_eq!(names(&files, &after), original);
    }

    #[test]
    fn sample_order_ignores_duplicate_loads_and_allows_reload_after_unload() {
        let mut bank = crate::playback::Effects::default();
        assert_eq!(bank.insert("kick").unwrap().as_ref(), ["kick"]);
        assert!(bank.insert("kick").unwrap().is_empty());
        assert_eq!(bank.insert("hat").unwrap().len(), 2);
        bank.erase("kick").unwrap();
        assert_eq!(bank.insert("kick").unwrap().len(), 2);
    }
}
