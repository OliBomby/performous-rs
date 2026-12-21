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
    let bytes = compiler.cpp(true).file("cmake/icu.c").expand();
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

fn main() {
    println!("cargo:rerun-if-changed=src/bridges.txt");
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
                .cpp(true)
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
    // Only CMake links the desktop entry, console and GL drivers. MinGW
    // also resolves unused hooks in a linked bridge translation unit.
    let bridges = include_str!("src/bridges.txt")
        .lines()
        .filter(|file| desktop || !matches!(*file, "src/cli/desktop.rs" | "src/cli/exception.rs"));
    #[cfg(any(feature = "native-tests", not(feature = "librsvg-rebind")))]
    let bridges = bridges.chain(["src/textures.rs"]);
    #[cfg(any(feature = "native-tests", not(feature = "portaudio")))]
    let bridges = bridges.chain(["src/settings/locale.rs", "src/devices.rs"]);
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    let bridges = bridges.chain(["src/game.rs", "src/cli.rs"]);
    #[cfg(feature = "native-tests")]
    let bridges = bridges.chain([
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
    ]);
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let native_paths = windows && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu");
    let bridges = bridges.chain(
        (native_paths || cfg!(any(feature = "native-tests", not(feature = "desktop-sdl"))))
            .then_some("src/logging.rs"),
    );
    // The MinGW and Unix pickers sort folders directly in Rust.
    let bridges =
        bridges.chain((native_paths || cfg!(feature = "native-tests")).then_some("src/browser.rs"));
    println!("cargo:rerun-if-changed=cmake/stdlib.cpp");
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
    let libcxx = configure("libcxx", identifies("performous_libcxx"));
    configure("wide_hash", identifies("performous_wide_hash"));
    let native_sort = configure("native_sort", !identifies("performous_sort"));
    let native_shuffle = configure("native_shuffle", !identifies("performous_shuffle"));
    let native_tables = configure(
        "native_tables",
        (!libcxx && !identifies("performous_gnu"))
            || std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").as_deref() != Ok("64")
            || std::env::var("CARGO_CFG_TARGET_ENDIAN").as_deref() != Ok("little"),
    );
    let bridges = bridges
        .chain((!desktop || native_tables).then_some("src/platform/tables.rs"))
        .chain((!desktop || native_sort || native_shuffle).then_some("src/platform/reference.rs"));
    // CMake links the desktop codecs and image decoder.
    println!("cargo:rerun-if-env-changed=PERFORMOUS_DESKTOP");
    let mut build = cxx_build::bridges(bridges.clone());
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    build.define("PERFORMOUS_SCRIPTED_FRAMES", None);
    println!("cargo:rustc-check-cfg=cfg(performous_desktop)");
    if !desktop {
        build.define("PERFORMOUS_CORE_ONLY", None);
        #[cfg(feature = "portaudio")]
        {
            cc::Build::new()
                .file("cmake/portaudio.c")
                .compile("performous-audio");
            println!("cargo:rerun-if-changed=cmake/portaudio.c");
        }
    } else {
        println!("cargo:rustc-cfg=performous_desktop");
    }
    println!("cargo:rustc-check-cfg=cfg(performous_clang)");
    if build.get_compiler().is_like_clang() {
        println!("cargo:rustc-cfg=performous_clang");
    }
    #[cfg(feature = "native-tests")]
    {
        build.include("testing").file("testing/controllerfilter.cc");
        println!("cargo:rerun-if-changed=testing/articleexpression.hh");
        println!("cargo:rerun-if-changed=testing/encodinghost.hh");
        println!("cargo:rerun-if-changed=testing/songloader.hh");
        println!("cargo:rerun-if-changed=testing/shaderhost.hh");
        println!("cargo:rerun-if-changed=testing/controllerfilter.cc");
        println!("cargo:rerun-if-changed=testing/controllerhost.hh");
    }
    build
        .include("game")
        .std("c++17")
        .compile("performous-bridge");
    println!("cargo:rerun-if-changed=game/order.hh");
    println!("cargo:rerun-if-changed=game/application.hh");
    println!("cargo:rerun-if-changed=game/streamhost.hh");
    println!("cargo:rerun-if-changed=game/mixorder.hh");
    println!("cargo:rerun-if-changed=testing/codec.hh");
    println!("cargo:rerun-if-changed=game/capture.hh");
    #[cfg(not(feature = "librsvg-rebind"))]
    println!("cargo:rerun-if-changed=game/legacy/svg.hh");
    println!("cargo:rerun-if-changed=game/texturedecode.hh");
    println!("cargo:rerun-if-changed=game/framehost.hh");
    println!("cargo:rerun-if-changed=game/logplatform.hh");
    println!("cargo:rerun-if-changed=game/scorehost.hh");
    println!("cargo:rerun-if-changed=game/settingshost.hh");
    println!("cargo:rerun-if-changed=game/songview.hh");
    for path in bridges {
        println!("cargo:rerun-if-changed={path}");
    }
}
