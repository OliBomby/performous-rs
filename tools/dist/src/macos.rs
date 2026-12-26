//! Stage, relink, sign and launch-check the app before creating a disk image.
use super::{Result, build, copy, install_data, run};
use std::{
    collections::HashSet,
    env, fs,
    path::Path,
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

fn output(command: &mut Command) -> Result<String> {
    let output = command.stderr(Stdio::inherit()).output()?;
    if !output.status.success() {
        return Err(format!("Command failed: {command:?}").into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn bundle_version(release: &str) -> Result<String> {
    // Finder needs a numeric version even for release candidates and development builds.
    let numeric = release.split(['-', '+']).next().unwrap();
    if numeric.split('.').count() == 3 && numeric.split('.').all(|part| part.parse::<u32>().is_ok()) {
        return Ok(numeric.to_owned());
    }
    // Local builds can use arbitrary version labels.
    let metadata: serde_json::Value = serde_json::from_str(&output(Command::new(env!("CARGO")).args([
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version=1",
    ]))?)?;
    let version = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|item| item["name"] == "performous")
        .and_then(|item| item["version"].as_str())
        .ok_or("Missing package version")?;
    Ok(version.to_owned())
}

fn write_plist(contents: &Path, release: &str) -> Result {
    let version = bundle_version(release)?;
    let plist = include_str!("../../../osx-utils/resources/Info.plist.in")
        .replace("@MACOSX_BUNDLE_SHORT_VERSION_STRING@", &version)
        .replace("@MACOSX_BUNDLE_BUNDLE_VERSION@", &version)
        .replace(
            "__PERFORMOUS_MIN_OS_VERSION__",
            &env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "15.0".into()),
        )
        .replace("@MACOSX_BUNDLE_COPYRIGHT@", "The Performous Team");
    fs::write(contents.join("Info.plist"), plist)?;
    Ok(())
}

fn duplicate_rpaths(commands: &str) -> Vec<&str> {
    let mut seen = HashSet::new();
    let mut lines = commands.lines().map(str::trim);
    let mut duplicates = Vec::new();
    while let Some(line) = lines.next() {
        if line == "cmd LC_RPATH"
            && let Some(path) = lines.nth(1).and_then(|s| s.strip_prefix("path "))
            && let Some((path, _)) = path.rsplit_once(" (offset ")
            && !seen.insert(path)
        {
            duplicates.push(path);
        }
    }
    duplicates
}

fn relink(target: &Path) -> Result {
    // dylibbundler can add the same rpath for multiple transitive dependencies.
    let commands = output(Command::new("otool").arg("-l").arg(target))?;
    let duplicates = duplicate_rpaths(&commands);
    if duplicates.is_empty() {
        return Ok(());
    }
    for path in duplicates {
        run(Command::new("install_name_tool")
            .args(["-delete_rpath", path])
            .arg(target))?;
    }
    run(Command::new("codesign")
        .args([
            "--force",
            "--deep",
            "--preserve-metadata=entitlements,requirements,flags,runtime",
            "--sign",
            "-",
        ])
        .arg(target))
}

fn verify_links(target: &Path, libraries: &str) -> Result {
    for line in libraries.lines().skip(1) {
        let path = line.trim().split(" (compatibility version ").next().unwrap();
        if !["@executable_path/", "/usr/lib/", "/System/"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
        {
            return Err(format!("{} still depends on {path}", target.display()).into());
        }
    }
    Ok(())
}

fn timed(command: &mut Command) -> Result<ExitStatus> {
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(format!("Timed out after 30 seconds: {command:?}").into());
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn verify_launch(exe: &Path) -> Result {
    let status = timed(Command::new(exe).arg("--version"))?;
    if !status.success() {
        if status.code().is_none() {
            // Diagnostics are best effort when a signal terminates the app.
            let _ = timed(
                Command::new("lldb")
                    .args(["-b", "-o", "run", "-o", "bt all", "--"])
                    .arg(exe)
                    .arg("--version"),
            );
        }
        return Err(format!("Performous.app failed to launch ({status})").into());
    }
    Ok(())
}

fn bundle(app: &Path) -> Result {
    let exe = app.join("Contents/MacOS/Performous");
    let resources = app.join("Contents/Resources");
    let lib = resources.join("lib");
    for name in ["themes", "sounds", "shaders", "config", "backgrounds"] {
        let dir = resources.join(name);
        if fs::read_dir(&dir)?.next().transpose()?.is_none() {
            return Err(format!("Missing game data in {}", dir.display()).into());
        }
    }
    run(Command::new("dylibbundler")
        .args(["-od", "-b", "-x"])
        .arg(&exe)
        .arg("-d")
        .arg(&lib)
        .args(["-p", "@executable_path/../Resources/lib/"]))?;
    // Homebrew's SDL2 compatibility layer opens SDL3 at runtime. It is
    // invisible to dylibbundler and must sit beside SDL2 under this name.
    if Command::new("pkg-config")
        .args(["--exists", "sdl2-compat"])
        .status()?
        .success()
    {
        let dir = output(Command::new("pkg-config").args(["--variable=libdir", "sdl3"]))?;
        let sdl3 = lib.join("libSDL3.dylib");
        copy(Path::new(dir.trim()).join("libSDL3.dylib"), &sdl3)?;
        run(Command::new("chmod").arg("u+w").arg(&sdl3))?;
        run(Command::new("install_name_tool")
            .args(["-id", "@executable_path/../Resources/lib/libSDL3.dylib"])
            .arg(&sdl3))?;
        run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&sdl3))?;
    }
    let mut targets = vec![exe.clone()];
    for entry in fs::read_dir(lib)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "dylib") {
            targets.push(path);
        }
    }
    if targets.len() == 1 {
        return Err("No bundled dylibs".into());
    }
    for target in &targets {
        relink(target)?;
    }
    run(Command::new("codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(app))?;
    for target in &targets {
        let libraries = output(Command::new("otool").arg("-L").arg(target))?;
        verify_links(target, &libraries)?;
    }
    verify_launch(&exe)
}

pub(super) fn package(cargo: &mut Command, dir: &Path, dmg: bool) -> Result {
    let game = build(cargo)?;
    let app = dir.join("Performous.app");
    let contents = app.join("Contents");
    let resources = contents.join("Resources");
    copy(&game.executable, &contents.join("MacOS/Performous"))?;
    install_data(&resources, &resources.join("Locale"), || Command::new("msgfmt"))?;
    copy(
        "osx-utils/resources/performous.icns",
        &resources.join("performous.icns"),
    )?;
    write_plist(&contents, &game.version)?;
    bundle(&app)?;
    if dmg {
        #[cfg(target_os = "macos")]
        disk_image(&app, game.release_version()?)?;
        #[cfg(not(target_os = "macos"))]
        return Err("DMG creation requires macOS".into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn disk_image(app: &Path, version: &str) -> Result {
    use mkdmg::{
        Dmg, Symlink,
        layout::{Point, WindowRect},
    };
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        arch => arch,
    };
    let parent = app
        .parent()
        .and_then(Path::parent)
        .ok_or("Expected a macOS staging directory")?;
    let output = parent.join(format!("performous-rs-{version}-macos-{arch}.dmg"));
    let temp = tempfile::tempdir_in(parent)?;
    let background = temp.path().join("background.tiff");
    run(Command::new("tiffutil")
        .args([
            "-cathidpicheck",
            "osx-utils/resources/dmg-bg.png",
            "osx-utils/resources/dmg-bg@2x.png",
            "-out",
        ])
        .arg(&background))?;
    let image = temp.path().join("image.dmg");
    Dmg {
        volume_name: "Performous".into(),
        output: image.clone(),
        contents: vec![app.to_owned()],
        symlinks: vec![Symlink {
            name: "Applications".into(),
            target: "/Applications".into(),
        }],
        icons: vec![
            ("Performous.app".into(), Point { x: 221, y: 296 }),
            ("Applications".into(), Point { x: 592, y: 296 }),
        ],
        background: Some(background),
        volume_icon: Some(app.join("Contents/Resources/performous.icns")),
        window: WindowRect {
            x: 50.,
            y: 50.,
            width: 781.,
            height: 643.,
        },
        icon_size: 128,
        text_size: 16,
        ..Dmg::default()
    }
    .create()?;
    run(Command::new("hdiutil").arg("verify").arg(&image))?;
    fs::rename(image, &output)?;
    println!("Created {}", output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_versions_follow_the_numeric_part_of_the_tag() -> Result {
        let contents = tempfile::tempdir()?;
        for release in ["2.3.4", "2.3.4-rc1", "2.3.4+5-git-abc1234"] {
            write_plist(contents.path(), release)?;
            let plist = fs::read_to_string(contents.path().join("Info.plist"))?;
            assert_eq!(plist.matches("<string>2.3.4</string>").count(), 2, "{release}");
        }
        Ok(())
    }

    #[test]
    fn only_repeated_rpaths_are_removed() {
        let entry = "cmd LC_RPATH\n cmdsize 48\n path /a b (offset 12)\n";
        let commands = format!("{entry}cmd LC_LOAD_DYLIB\n cmdsize 48\n path /a b (offset 12)\n{entry}{entry}");
        assert_eq!(duplicate_rpaths(&commands), ["/a b", "/a b"]);
    }

    #[test]
    fn reject_libraries_from_the_build_machine() {
        let exe = Path::new("Performous");
        let good = "Performous:\n\t@executable_path/../Resources/lib/a.dylib (compatibility version 1.0)\n\t/usr/lib/b.dylib\n\t/System/Library/Frameworks/C";
        verify_links(exe, good).unwrap();
        assert!(verify_links(exe, &format!("{good}\n\t/opt/homebrew/lib/a.dylib")).is_err());
    }
}
