//! Publish the alternate as an ordinary UltraStar song beside the original.
use super::Result;
use crate::{charts, encoding};
use std::borrow::Cow;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

fn is_txt(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
}

fn parse(bytes: &[u8]) -> Result<(Cow<'_, str>, charts::types::Metadata)> {
    let text = encoding::decode(bytes, &[])?;
    if charts::format(bytes, &text)? != charts::types::Format::Txt {
        return Err("Not an UltraStar chart".into());
    }
    let meta = charts::txt_header(&text, &mut 0, false, false)?;
    if meta.title.is_empty() || meta.artist.is_empty() {
        return Err("Missing title or artist".into());
    }
    Ok((text, meta))
}

pub(super) fn create(source: &Path, audio: &Path) -> Result<bool> {
    if !is_txt(source) {
        return Ok(false);
    }
    let target = source.with_extension("off-vocal.txt");
    if target.try_exists()? {
        return Ok(false);
    }
    let folder = source.parent().ok_or("Missing chart directory")?;
    let bytes = charts::read_chart(source)?;
    let (text, meta) = parse(&bytes)?;
    // Existing off-vocal editions can have any title or chart filename.
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path != source
            && is_txt(&path)
            && let Ok(bytes) = charts::read_chart(&path)
            && let Ok((_, other)) = parse(&bytes)
            && dunce::canonicalize(folder.join(other.audio)).is_ok_and(|path| path == audio)
        {
            return Ok(false);
        }
    }

    // Keep a relative audio reference, including subfolders and ../ paths.
    let hint = Path::new(&meta.audio).with_file_name(audio.file_name().ok_or("Missing mix name")?);
    let reference = if dunce::canonicalize(folder.join(&hint)).is_ok_and(|path| path == audio) {
        &hint
    } else {
        audio
    };
    let reference = reference.to_str().ok_or("Invalid mix filename")?;
    if reference.contains(['\n', '\r']) {
        return Err("Invalid mix filename".into());
    }

    let (header, notes) = text.split_at(meta.body);
    let mut copy = String::with_capacity(text.len());
    if bytes.starts_with(b"\xef\xbb\xbf") {
        copy.push('\u{feff}');
    }
    let mut has_audio = false;
    for row in header.split_inclusive('\n') {
        let Some((key, _)) = row.strip_prefix('#').and_then(|line| line.split_once(':')) else {
            copy.push_str(row);
            continue;
        };
        let value = match key.trim_ascii().to_ascii_uppercase().as_str() {
            "TITLE" => &format!("{} (Off-vocal)", meta.title),
            "MP3" | "AUDIO" => {
                has_audio = true;
                reference
            }
            "ENCODING" if matches!(text, Cow::Owned(_)) => "UTF8",
            _ => {
                copy.push_str(row);
                continue;
            }
        };
        copy.push_str(&format!("#{key}:{value}"));
        copy.push_str(if row.ends_with("\r\n") { "\r\n" } else { "\n" });
    }
    if !has_audio {
        copy.push_str(&format!("#MP3:{reference}\n"));
    }
    copy.push_str(notes);
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(copy.as_bytes())?;
    file.persist_noclobber(target)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn keeps_relative_audio_paths_and_the_entire_note_body() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("曲.TXT");
        fs::create_dir(dir.path().join("media"))?;
        let audio = dunce::canonicalize(dir.path())?.join("media/曲.off-vocal.ogg");
        fs::write(&audio, [])?;
        let headers =
            "\u{feff}#TITLE:曲\r\n#ARTIST:歌手\r\n#BPM:120\r\n#GAP:123\r\n#VIDEO:video.mp4\r\n";
        let notes = "P 1\r\n: 0 1 4 hi\r\nP 2\r\n: 0 1 4 你\r\nE";
        fs::write(
            &source,
            format!("{headers}#MP3:old.mp3\r\n#audio:media/曲.mp3\r\n{notes}"),
        )?;
        assert!(create(&source, &audio)?);
        let target = source.with_extension("off-vocal.txt");
        let copy = fs::read_to_string(&target)?;
        assert_eq!(
            copy.replace(std::path::MAIN_SEPARATOR, "/"),
            format!(
                "{}#MP3:media/曲.off-vocal.ogg\r\n#audio:media/曲.off-vocal.ogg\r\n{notes}",
                headers.replace("TITLE:曲", "TITLE:曲 (Off-vocal)")
            )
        );
        assert!(!create(&source, &audio)?);
        assert_eq!(fs::read_to_string(&target)?, copy);
        Ok(())
    }

    #[test]
    fn existing_editions_and_unrelated_files_are_left_alone() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("song.txt");
        let audio = dunce::canonicalize(dir.path())?.join("instrumental.ogg");
        fs::write(&audio, [])?;
        fs::write(&source, "#TITLE:Song\n#ARTIST:Test\n#AUDIO:main.ogg\nE")?;
        let custom = dir.path().join("My karaoke.TXT");
        let contents = "#TITLE:My version\n#ARTIST:Test\n#MP3:./instrumental.ogg\nE";
        fs::write(&custom, contents)?;
        assert!(!create(&source, &audio)?);
        let target = source.with_extension("off-vocal.txt");
        assert!(!target.exists());
        assert_eq!(fs::read_to_string(custom)?, contents);
        fs::write(&target, "user file")?;
        assert!(!create(&source, &audio)?);
        assert_eq!(fs::read_to_string(target)?, "user file");
        assert!(!create(&source.with_extension("sm"), &audio)?);
        Ok(())
    }
}
