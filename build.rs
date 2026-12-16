fn main() {
    println!("cargo:rerun-if-changed=src/bridges.txt");
    let desktop = std::env::var_os("PERFORMOUS_DESKTOP").is_some();
    // Only CMake links the desktop entry, console and GL drivers. MinGW
    // also resolves unused hooks in a linked bridge translation unit.
    let bridges = include_str!("src/bridges.txt").lines().filter(|file| {
        desktop
            || !matches!(
                *file,
                "src/cli/desktop.rs" | "src/cli/exception.rs" | "src/sdl.rs"
            )
    });
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    let bridges = bridges.chain(["src/game.rs", "src/cli.rs"]);
    #[cfg(feature = "native-tests")]
    let bridges = bridges.chain([
        "src/image.rs",
        "src/settings.rs",
        "src/assets.rs",
        "src/database.rs",
        "src/charts.rs",
        "src/library.rs",
        "src/scores.rs",
        "src/fixtures.rs",
    ]);
    // The MinGW and Unix pickers sort folders directly in Rust.
    let native_paths = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu");
    let bridges =
        bridges.chain((native_paths || cfg!(feature = "native-tests")).then_some("src/browser.rs"));
    // Tests compare against the linked STL. Only different word sizes,
    // byte orders and the Microsoft STL still require native tables.
    println!("cargo:rustc-check-cfg=cfg(performous_native_tables)");
    let native_tables = std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").as_deref() != Ok("64")
        || std::env::var("CARGO_CFG_TARGET_ENDIAN").as_deref() != Ok("little")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if native_tables {
        println!("cargo:rustc-cfg=performous_native_tables");
    }
    let bridges = bridges.chain((!desktop || native_tables).then_some("src/platform/tables.rs"));
    // CMake links the desktop codecs and image decoder.
    println!("cargo:rerun-if-env-changed=PERFORMOUS_DESKTOP");
    let mut build = cxx_build::bridges(bridges.clone());
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    build.define("PERFORMOUS_SCRIPTED_FRAMES", None);
    println!("cargo:rustc-check-cfg=cfg(performous_desktop)");
    if !desktop {
        build
            .define("PERFORMOUS_CORE_ONLY", None)
            .file("game/controllers.cc");
        println!("cargo:rerun-if-changed=game/controllers.cc");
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
        println!("cargo:rerun-if-changed=testing/controllerfilter.cc");
    }
    build
        .include("game")
        .file("game/logplatform.cc")
        .std("c++17")
        .compile("performous-bridge");
    println!("cargo:rerun-if-changed=game/random.hh");
    println!("cargo:rerun-if-changed=game/order.hh");
    println!("cargo:rerun-if-changed=game/controllerhost.hh");
    println!("cargo:rerun-if-changed=game/application.hh");
    println!("cargo:rerun-if-changed=game/streamhost.hh");
    println!("cargo:rerun-if-changed=game/mixorder.hh");
    println!("cargo:rerun-if-changed=game/surfacehost.hh");
    println!("cargo:rerun-if-changed=game/shaderhost.hh");
    println!("cargo:rerun-if-changed=game/texthost.hh");
    println!("cargo:rerun-if-changed=game/encodinghost.hh");
    println!("cargo:rerun-if-changed=game/codec.hh");
    println!("cargo:rerun-if-changed=game/tempo.hh");
    println!("cargo:rerun-if-changed=game/capture.hh");
    println!("cargo:rerun-if-changed=game/texturedecode.hh");
    println!("cargo:rerun-if-changed=game/framehost.hh");
    println!("cargo:rerun-if-changed=game/logplatform.hh");
    println!("cargo:rerun-if-changed=game/logplatform.cc");
    println!("cargo:rerun-if-changed=game/songloader.hh");
    println!("cargo:rerun-if-changed=game/scorehost.hh");
    println!("cargo:rerun-if-changed=game/settingshost.hh");
    println!("cargo:rerun-if-changed=game/songview.hh");
    for path in bridges {
        println!("cargo:rerun-if-changed={path}");
    }
}
