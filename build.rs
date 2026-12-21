// Read the target headers even when cross-compiling. Configure the Rust
// implementations and build only the reference bridges the target needs.
fn configure(name: &str, enabled: bool) -> bool {
    println!("cargo:rustc-check-cfg=cfg(performous_{name})");
    if enabled {
        println!("cargo:rustc-cfg=performous_{name}");
    }
    enabled
}

fn configure_icu() {
    println!("cargo:rerun-if-env-changed=PERFORMOUS_ICU_INCLUDE");
    println!("cargo:rerun-if-changed=cmake/icu.c");
    let mut compiler = cc::Build::new();
    if let Some(dir) = std::env::var_os("PERFORMOUS_ICU_INCLUDE") {
        let dir = std::path::PathBuf::from(dir);
        for header in ["uvernum.h", "uconfig.h", "uloc.h"] {
            println!(
                "cargo:rerun-if-changed={}",
                dir.join("unicode").join(header).display()
            );
        }
        compiler.include(dir);
    }
    // Use the target compiler, including for universal macOS builds.
    let bytes = compiler.file("cmake/icu.c").expand();
    let headers = String::from_utf8_lossy(&bytes);
    let value = |key: &str| {
        headers
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .and_then(|line| line.split('"').nth(1))
            .expect("ICU header constant")
    };
    let suffix = value("performous_icu_symbol")
        .strip_prefix("u_errorName")
        .expect("ICU C symbol suffix");
    let capacity: usize = value("performous_icu_capacity")
        .parse()
        .expect("ICU locale capacity");
    println!("cargo:rustc-env=PERFORMOUS_ICU_SUFFIX={suffix}");
    println!("cargo:rustc-env=PERFORMOUS_ICU_CAPACITY={capacity}");
}

fn configure_mingw_time() {
    let mingw = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let mut compiler = cc::Build::new();
    let bytes = if mingw {
        println!("cargo:rerun-if-changed=cmake/mingw_time.c");
        compiler.file("cmake/mingw_time.c").expand()
    } else {
        Vec::new()
    };
    let headers = String::from_utf8_lossy(&bytes);
    configure("time32", headers.contains("performous_time32"));
    if configure("mingw_time", headers.contains("performous_get_timezone")) {
        compiler.compile("performous-mingw-time");
    }
}

fn main() {
    configure_mingw_time();
    let desktop = std::env::var_os("PERFORMOUS_DESKTOP").is_some();
    println!("cargo:rerun-if-env-changed=PERFORMOUS_AVUTIL_INCLUDE");
    println!("cargo:rerun-if-changed=cmake/av_version.c");
    configure(
        "ch_layout",
        desktop && {
            let path = std::path::PathBuf::from(
                std::env::var_os("PERFORMOUS_AVUTIL_INCLUDE").expect("FFmpeg headers"),
            );
            println!(
                "cargo:rerun-if-changed={}",
                path.join("libavutil/version.h").display()
            );
            let bytes = cc::Build::new()
                .include(path)
                .file("cmake/av_version.c")
                .expand();
            String::from_utf8_lossy(&bytes).contains("performous_has_ch_layout")
        },
    );
    if desktop {
        configure_icu();
    }
    println!("cargo:rerun-if-env-changed=PERFORMOUS_PORTMIDI");
    configure(
        "portmidi",
        desktop && std::env::var_os("PERFORMOUS_PORTMIDI").is_some(),
    );
    println!("cargo:rerun-if-env-changed=PERFORMOUS_AVDEVICE");
    configure(
        "avdevice",
        desktop && std::env::var_os("PERFORMOUS_AVDEVICE").is_some(),
    );
    println!("cargo:rerun-if-env-changed=PERFORMOUS_DESKTOP");
    configure("desktop", desktop);
    #[cfg(all(feature = "portaudio", not(feature = "native-tests")))]
    if !desktop {
        cc::Build::new()
            .file("cmake/portaudio.c")
            .compile("performous-audio");
        println!("cargo:rerun-if-changed=cmake/portaudio.c");
    }
    #[cfg(feature = "native-compat")]
    configure_native(desktop);
    #[cfg(not(feature = "native-compat"))]
    configure_rust();
}

fn rust_tables() -> bool {
    let width = std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap();
    let little = std::env::var("CARGO_CFG_TARGET_ENDIAN").as_deref() == Ok("little");
    little && matches!(width.as_str(), "32" | "64")
}

// Match the reference packages on the supported targets. Custom
// standard libraries can be detected with the native-compat feature.
#[cfg(not(feature = "native-compat"))]
fn configure_rust() {
    let target = |key| std::env::var(key).unwrap();
    let os = target("CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=PERFORMOUS_LIBCXX");
    let libcxx = configure(
        "libcxx",
        os == "macos"
            || std::env::var_os("PERFORMOUS_LIBCXX").is_some()
            || (os == "windows" && target("CARGO_CFG_TARGET_ABI") == "llvm"),
    );
    let mingw = os == "windows" && target("CARGO_CFG_TARGET_ENV") == "gnu";
    assert!(rust_tables(), "enable native-compat for this target");
    println!("cargo:rerun-if-env-changed=PERFORMOUS_LIBCXX_LEGACY");
    configure(
        "libcxx_legacy",
        libcxx && std::env::var_os("PERFORMOUS_LIBCXX_LEGACY").is_some(),
    );
    let msvc = configure("msvc", os == "windows" && !mingw);
    configure(
        "msvc_1451",
        msvc && {
            println!("cargo:rerun-if-changed=cmake/msvc.c");
            let target = cc::Build::new().file("cmake/msvc.c").expand();
            String::from_utf8_lossy(&target).contains("performous_msvc_1451")
        },
    );
    println!("cargo:rerun-if-env-changed=PERFORMOUS_GNU_LEGACY");
    configure(
        "gnu_legacy",
        std::env::var_os("PERFORMOUS_GNU_LEGACY").is_some(),
    );
    configure("wide_hash", false);
    configure("clang", cc::Build::new().get_compiler().is_like_clang());
    for name in ["native_sort", "native_shuffle", "native_tables", "bridge"] {
        configure(name, false);
    }
}

#[cfg(feature = "native-compat")]
fn configure_native(desktop: bool) {
    let bridges = std::iter::empty::<&str>();
    #[cfg(feature = "native-tests")]
    let bridges = bridges
        .chain(desktop.then_some("src/cli/exception.rs"))
        .chain([
            "src/textures.rs",
            "src/settings/locale.rs",
            "src/devices.rs",
            "src/game.rs",
            "src/cli.rs",
            "src/playback.rs",
            "src/input.rs",
            "src/catalog.rs",
            "src/shader.rs",
            "src/display.rs",
            "src/image.rs",
            "src/settings.rs",
            "src/assets.rs",
            "src/database.rs",
            "src/charts.rs",
            "src/library.rs",
            "src/scores.rs",
            "src/fixtures.rs",
            "src/browser.rs",
            "src/encoding.rs",
            "src/logging.rs",
        ]);
    println!("cargo:rerun-if-changed=cmake/stdlib.cpp");
    println!("cargo:rerun-if-changed=cmake/msvc.c");
    let headers = cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("cmake/stdlib.cpp")
        .expand();
    let identifies = |name: &str| {
        headers
            .split(u8::is_ascii_whitespace)
            .any(|s| s == name.as_bytes())
    };
    configure("gnu_legacy", identifies("performous_gnu_legacy"));
    configure("msvc_1451", identifies("performous_msvc_1451"));
    let msvc = configure("msvc", identifies("performous_msvc"));
    configure("libcxx_legacy", identifies("performous_libcxx_legacy"));
    let libcxx = configure("libcxx", identifies("performous_libcxx"));
    configure("wide_hash", identifies("performous_wide_hash"));
    let native_sort = configure("native_sort", !identifies("performous_sort"));
    let native_shuffle = configure("native_shuffle", !identifies("performous_shuffle"));
    let gnu = identifies("performous_gnu");
    let native_tables = configure("native_tables", !(libcxx || msvc || gnu) || !rust_tables());
    let bridges = bridges
        .chain((!desktop || native_tables).then_some("src/platform/tables.rs"))
        .chain((!desktop || native_sort || native_shuffle).then_some("src/platform/reference.rs"));
    configure(
        "clang",
        cc::Build::new().cpp(true).get_compiler().is_like_clang(),
    );
    if !configure("bridge", bridges.clone().next().is_some()) {
        return;
    }
    let mut build = cxx_build::bridges(bridges.clone());
    if !desktop {
        build.define("PERFORMOUS_CORE_ONLY", None);
    }
    #[cfg(feature = "native-tests")]
    {
        build.include("testing").file("testing/controllerfilter.cc");
        for fixture in [
            "application.hh",
            "articleexpression.hh",
            "capture.hh",
            "codec.hh",
            "controllerfilter.cc",
            "controllerhost.hh",
            "encodinghost.hh",
            "framehost.hh",
            "logplatform.hh",
            "scorehost.hh",
            "settingshost.hh",
            "shaderhost.hh",
            "songloader.hh",
            "streamhost.hh",
            "texturedecode.hh",
        ] {
            println!("cargo:rerun-if-changed=testing/{fixture}");
        }
    }
    build
        .include("cmake/compat")
        .std("c++17")
        .compile("performous-bridge");
    println!("cargo:rerun-if-changed=cmake/compat/order.hh");
    println!("cargo:rerun-if-changed=cmake/compat/mixorder.hh");
    for path in bridges {
        println!("cargo:rerun-if-changed={path}");
    }
}
