//! Build the desktop bindings against the same libraries used for playback.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

#[path = "native/windows.rs"]
mod windows;

fn configure(name: &str, enabled: bool) {
    println!("cargo:rustc-check-cfg=cfg(performous_{name})");
    if enabled {
        println!("cargo:rustc-cfg=performous_{name}");
    }
}

fn package(name: &str) -> pkg_config::Library {
    pkg_config::probe_library(name).unwrap_or_else(|e| panic!("Missing development package {name}: {e}"))
}

fn probe(source: &str, dirs: &[PathBuf]) -> String {
    String::from_utf8_lossy(&cc::Build::new().includes(dirs).file(source).expand()).into_owned()
}

fn icu() {
    let lib = package("icu-i18n");
    // Fedora's icu-i18n.pc does not link the common APIs we call directly.
    package("icu-uc");
    let headers = probe("native/icu.c", &lib.include_paths);
    let value = |key: &str| {
        headers
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .and_then(|line| line.split('"').nth(1))
            .expect("ICU header constant")
    };
    let suffix = value("performous_icu_symbol")
        .strip_prefix("u_errorName")
        .expect("ICU symbol suffix");
    let capacity: usize = value("performous_icu_capacity").parse().expect("ICU locale capacity");
    println!("cargo:rustc-env=PERFORMOUS_ICU_SUFFIX={suffix}");
    println!("cargo:rustc-env=PERFORMOUS_ICU_CAPACITY={capacity}");
}

fn version() -> String {
    println!("cargo:rerun-if-env-changed=PERFORMOUS_VERSION");
    if let Ok(value) = env::var("PERFORMOUS_VERSION") {
        return value;
    }
    if let Ok(head) = fs::read_to_string(".git/HEAD") {
        println!("cargo:rerun-if-changed=.git/HEAD");
        if let Some(branch) = head.trim().strip_prefix("ref: ") {
            println!("cargo:rerun-if-changed=.git/{branch}");
        }
        // The fork inherits upstream tags. Only use a tag at this commit.
        if let Ok(out) = Command::new("git")
            .args(["describe", "--tags", "--exact-match", "--match", "[0-9]*"])
            .output()
            && out.status.success()
        {
            return String::from_utf8_lossy(&out.stdout).trim().to_owned();
        }
        if let Ok(out) = Command::new("git").args(["rev-parse", "--short=7", "HEAD"]).output()
            && out.status.success()
        {
            let hash = String::from_utf8_lossy(&out.stdout);
            return format!("{}+git-{}", env!("CARGO_PKG_VERSION"), hash.trim());
        }
    }
    env!("CARGO_PKG_VERSION").into()
}

fn camera(av: &pkg_config::Library) -> bool {
    if !cfg!(feature = "webcam") {
        return false;
    }
    if pkg_config::probe_library("libavdevice").is_ok() {
        return true;
    }
    // Some Linux distributions install only the versioned runtime library.
    // libavdevice shares libavformat's major and needs no additional headers.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let version = av.version.split('.').next().unwrap();
        let name = format!("libavdevice.so.{version}");
        for path in &av.link_paths {
            if path.join(&name).is_file() {
                println!("cargo:rustc-link-lib=dylib:+verbatim={name}");
                return true;
            }
        }
    }
    println!("cargo:warning=libavdevice unavailable, building without camera support");
    false
}

fn main() {
    println!("cargo:rerun-if-changed=native");
    let version = version();
    println!("cargo:rustc-env=PERFORMOUS_VERSION={version}");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let compiler = cc::Build::new().get_compiler();
    let clang = compiler.is_like_clang();
    let msvc = os == "windows" && env::var("CARGO_CFG_TARGET_ENV").unwrap() != "gnu";
    let apple = os == "macos";
    if apple {
        // Leave room for dylibbundler to replace Homebrew paths with longer app-relative names.
        println!("cargo:rustc-link-arg-bin=performous=-Wl,-headerpad_max_install_names");
    }
    let libcxx = apple
        || (os == "windows"
            && !msvc
            && (env::var("MSYSTEM").as_deref() == Ok("CLANG64")
                || env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("llvm")
                || compiler.path().to_string_lossy().to_lowercase().contains("clang64")));
    configure("clang", clang);
    configure("libcxx", libcxx);
    windows::configure(&version, os == "windows", msvc);

    let mut native = cc::Build::new();
    if os != "windows" {
        package("sdl2");
    }
    // Rust 1.89's GNU linker can discard libepoxy under --as-needed if
    // it appears before the driver archive that references its symbols.
    let epoxy = pkg_config::Config::new()
        .cargo_metadata(false)
        .probe("epoxy")
        .expect("Missing development package epoxy");
    native.includes(epoxy.include_paths);
    for name in [
        "portaudio-2.0",
        "libavcodec",
        "libswscale",
        "libswresample",
        "fontconfig",
    ] {
        native.includes(package(name).include_paths);
    }
    let format = package("libavformat");
    let util = package("libavutil");
    native.includes(&format.include_paths).includes(&util.include_paths);
    configure(
        "ch_layout",
        probe("native/av_version.c", &util.include_paths).contains("performous_has_ch_layout"),
    );
    let webcam = camera(&format);
    if webcam {
        native.define("USE_AVDEVICE", None);
    }
    configure("avdevice", webcam);
    let midi = cfg!(feature = "midi") && pkg_config::probe_library("portmidi").is_ok();
    if cfg!(feature = "midi") && !midi {
        println!("cargo:warning=portmidi unavailable, building without MIDI hardware");
    }
    configure("portmidi", midi);
    icu();
    if let Some(dir) = env::var_os("PERFORMOUS_AUBIO_SOURCE") {
        windows::aubio(Path::new(&dir));
    } else {
        native.includes(package("aubio").include_paths).file("native/aubio.c");
    }
    println!("cargo:rerun-if-env-changed=PERFORMOUS_AUBIO_SOURCE");
    native
        .files([
            "native/background.c",
            "native/epoxy.c",
            "native/av.c",
            "native/portaudio.c",
        ])
        .compile("performous-drivers");
    package("epoxy");
}
