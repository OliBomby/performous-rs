use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn configure(version: &str, windows: bool, msvc: bool) {
    let mingw = windows && !msvc;
    let headers = if mingw {
        super::probe("native/mingw_time.c", &[])
    } else {
        String::new()
    };
    super::configure("time32", headers.contains("performous_time32"));
    let needs_accessors = headers.contains("performous_get_timezone");
    super::configure("mingw_time", needs_accessors);
    if needs_accessors {
        cc::Build::new()
            .file("native/mingw_time.c")
            .compile("performous-time");
    }
    if !windows {
        return;
    }
    for file in [
        "graphics.def",
        "performous.ico",
        "performous.manifest",
        "performous.rc",
    ] {
        println!("cargo:rerun-if-changed=win32/{file}");
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("win32");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut rc = fs::read_to_string(root.join("performous.rc"))
        .unwrap()
        .replace("@PROJECT_VERSION@", version);
    let mut parts = version.split(['.', '-']);
    for field in ["MAJOR", "MINOR", "PATCH", "TWEAK"] {
        let number = parts
            .next()
            .and_then(|p| p.parse::<u16>().ok())
            .unwrap_or_default();
        rc = rc.replace(&format!("@VERSION_{field}@"), &number.to_string());
    }
    let source = out.join("performous.rc");
    fs::write(&source, rc).unwrap();
    let exports = root.join("graphics.def");
    let mut command;
    let resource;
    if msvc {
        resource = out.join("performous.res");
        command = Command::new("rc.exe");
        command.arg("/fo").arg(&resource).arg(&source);
        println!(
            "cargo:rustc-link-arg-bin=performous=/DEF:{}",
            exports.display()
        );
        println!("cargo:rustc-link-arg-bin=performous=/MANIFEST:NO");
    } else {
        resource = out.join("performous.o");
        let cc = cc::Build::new().get_compiler();
        let tool = env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        command = Command::new(tool);
        command
            .arg(format!("--preprocessor={}", cc.path().display()))
            .args([
                "--preprocessor-arg=-E",
                "--preprocessor-arg=-xc-header",
                "--preprocessor-arg=-DRC_INVOKED",
                "-O",
                "coff",
                "-i",
            ])
            .arg(&source)
            .arg("-o")
            .arg(&resource);
        println!("cargo:rustc-link-arg-bin=performous={}", exports.display());
    }
    assert!(
        command
            .current_dir(root)
            .status()
            .expect("Windows resource compiler")
            .success()
    );
    println!("cargo:rustc-link-arg-bin=performous={}", resource.display());
}

pub fn aubio(dir: &Path) {
    fn sources(build: &mut cc::Build, dir: &Path) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(build, &path);
            } else if path.extension().is_some_and(|ext| ext == "c") {
                build.file(path);
            }
        }
    }
    let mut build = cc::Build::new();
    let src = dir.join("src");
    println!("cargo:rerun-if-changed={}", src.display());
    build.include(&src).warnings(false);
    for flag in [
        "HAVE_FFTW3",
        "HAVE_FFTW3F",
        "HAVE_STDLIB_H",
        "HAVE_STDIO_H",
        "HAVE_MATH_H",
        "HAVE_STRING_H",
        "HAVE_LIMITS_H",
        "HAVE_STDARG_H",
        "HAVE_C99_VARARGS_MACROS",
        "HAVE_WIN_HACKS",
    ] {
        build.define(flag, "1");
    }
    // The preview uses a 1536-sample FFT. aubio's built-in FFT requires
    // powers of two, but its built-in vector operations work at any size.
    build.includes(super::package("fftw3f").include_paths);
    sources(&mut build, &src);
    // The Rust aubio wrapper comes after this crate in the link order.
    // Keep its definitions available until the final link.
    build.cargo_metadata(false).compile("aubio");
    println!(
        "cargo:rustc-link-search=native={}",
        env::var("OUT_DIR").unwrap()
    );
    println!("cargo:rustc-link-lib=static:+whole-archive=aubio");
}
