//! Publish complete files by renaming a sibling temporary file.
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::Path;

pub(crate) fn replace_file(
    dest: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    replace(dest, true, write)
}

// Cached data can always be regenerated. Avoid waiting for a disk sync per texture.
pub(crate) fn replace_cache(
    dest: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    replace(dest, false, write)
}

fn replace(
    dest: &Path,
    sync: bool,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    replace_while(dest, sync, || true, |out, _| write(out).map(|()| true))
}

// A previous run can leave a temporary file behind. Claim a fresh sibling
// exclusively so a failed or cancelled write only removes its own file.
pub(crate) fn replace_while<F: FnMut() -> bool>(
    dest: &Path,
    sync: bool,
    mut running: F,
    write: impl FnOnce(&mut BufWriter<File>, &mut F) -> io::Result<bool>,
) -> io::Result<()> {
    let pid = std::process::id();
    let mut temp = dest.as_os_str().to_os_string();
    temp.push(format!(".{pid}.tmp"));
    let mut retry = 0u64;
    let file = loop {
        match File::create_new(&temp) {
            Ok(file) => break file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if !running() {
                    return Ok(());
                }
                retry += 1;
                temp.clear();
                temp.push(dest);
                temp.push(format!(".{pid}.{retry}.tmp"));
            }
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        let mut out = BufWriter::new(file);
        if !write(&mut out, &mut running)? {
            // Discard the buffered tail without flushing a cancelled scan.
            drop(out.into_parts());
            return Ok(false);
        }
        out.flush()?;
        if sync {
            out.get_ref().sync_all()?;
        }
        drop(out);
        if !running() {
            return Ok(false);
        }
        fs::rename(&temp, dest)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(temp);
    }
    result.map(|_| ())
}

/// Reserve the lowest free number without racing another instance of the game.
pub(crate) fn numbered(
    directory: &Path,
    name: impl Fn(u32) -> String,
    write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>,
) -> io::Result<std::path::PathBuf> {
    for index in 1..=u32::MAX {
        let filename = directory.join(name(index));
        let file = match File::create_new(&filename) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        let mut out = BufWriter::new(file);
        let result = write(&mut out).and_then(|()| out.flush());
        drop(out);
        if result.is_err() {
            let _ = fs::remove_file(&filename);
        }
        return result.map(|()| filename);
    }
    Err(io::Error::other("No available filename"))
}

#[test]
fn overlapping_saves_only_remove_their_own_temporary_file() {
    let dir = std::env::temp_dir().join(format!("performous-overlap-{}", std::process::id()));
    let file = dir.join("scores.xml");
    let result = replace_file(&file, |outer| {
        outer.write_all(b"partial")?;
        replace_file(&file, |inner| inner.write_all(b"complete"))?;
        Err(io::Error::other("abandoned save"))
    });
    let saved = fs::read(&file);
    let count = fs::read_dir(&dir).unwrap().count();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(result.unwrap_err().to_string(), "abandoned save");
    assert_eq!(saved.unwrap(), b"complete");
    assert_eq!(count, 1);
}
