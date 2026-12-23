use super::{Result, run};
use std::{env, fmt::Write, fs, path::Path, process::Command};

// Enumerate the staged files so uninstall leaves user content in place.
// Remove each directory after its contents, and only if it is empty.
fn uninstall(dir: &Path, prefix: &str, script: &mut String) -> Result {
    let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Expected UTF-8 filenames")?;
        if name.contains(['"', '\r', '\n', '\\', '*', '?', '$']) {
            return Err(format!("Unsupported NSIS filename {name:?}").into());
        }
        let path = format!(r"{prefix}\{name}");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            uninstall(&entry.path(), &path, script)?;
            writeln!(script, r#"  RMDir "{path}""#)?;
        } else if kind.is_file() {
            writeln!(script, r#"  Delete "{path}""#)?;
        } else {
            return Err(format!("Expected a regular file or directory at {path}").into());
        }
    }
    Ok(())
}

pub(super) fn create(work: &Path, version: &str) -> Result {
    let mut commands = String::new();
    uninstall(&work.join("payload"), "$INSTDIR", &mut commands)?;
    let script = include_str!("../../../../win32/nsis/installer.nsi")
        .replace("@VERSION@", version)
        .replace("@UNINSTALL@", &commands);
    fs::write(work.join("installer.nsi"), script)?;
    for image in ["headerimage.bmp", "welcomefinishpage.bmp"] {
        fs::copy(Path::new("win32/nsis").join(image), work.join(image))?;
    }
    let tool = env::var_os("MAKENSIS").unwrap_or_else(|| "makensis".into());
    let encoding = if cfg!(windows) {
        "/INPUTCHARSET"
    } else {
        "-INPUTCHARSET"
    };
    run(Command::new(tool)
        .args([encoding, "UTF8"])
        .arg(work.join("installer.nsi")))?;
    let output = work
        .parent()
        .unwrap()
        .join(format!("performous-rs-{version}.exe"));
    fs::rename(work.join("installer.exe"), &output)?;
    println!("Created {}", output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstaller_removes_only_packaged_files_before_their_directories() -> Result {
        let temp = tempfile::tempdir()?;
        let theme = temp.path().join("themes/Two Words");
        fs::create_dir_all(&theme)?;
        fs::write(theme.join("café.svg"), "")?;
        let mut instructions = String::new();
        uninstall(temp.path(), "$INSTDIR", &mut instructions)?;
        assert_eq!(
            instructions,
            r#"  Delete "$INSTDIR\themes\Two Words\café.svg"
  RMDir "$INSTDIR\themes\Two Words"
  RMDir "$INSTDIR\themes"
"#
        );
        Ok(())
    }
}
