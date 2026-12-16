fn main() {
    println!("cargo:rerun-if-changed=src/bridges.txt");
    let bridges = include_str!("src/bridges.txt").lines();
    #[cfg(feature = "webserver")]
    let bridges = bridges.chain(["src/http.rs"]);
    #[cfg(feature = "native-tests")]
    let bridges = bridges.chain(["src/fixtures.rs"]);
    // CMake links the desktop codecs and image decoder.
    println!("cargo:rerun-if-env-changed=PERFORMOUS_DESKTOP");
    let mut build = cxx_build::bridges(bridges.clone());
    #[cfg(any(feature = "native-tests", not(feature = "desktop-sdl")))]
    build.define("PERFORMOUS_SCRIPTED_FRAMES", None);
    println!("cargo:rustc-check-cfg=cfg(performous_desktop)");
    if std::env::var_os("PERFORMOUS_DESKTOP").is_none() {
        build
            .define("PERFORMOUS_CORE_ONLY", None)
            .file("game/controllers.cc");
        println!("cargo:rerun-if-changed=game/controllers.cc");
    } else {
        println!("cargo:rustc-cfg=performous_desktop");
    }
    build
        .include("game")
        .file("game/logplatform.cc")
        .file("game/controllerfilter.cc")
        .std("c++17")
        .compile("performous-bridge");
    println!("cargo:rerun-if-changed=game/random.hh");
    println!("cargo:rerun-if-changed=game/order.hh");
    println!("cargo:rerun-if-changed=game/controllerhost.hh");
    println!("cargo:rerun-if-changed=game/controllerfilter.cc");
    println!("cargo:rerun-if-changed=game/application.hh");
    println!("cargo:rerun-if-changed=game/graphic/window.hh");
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
    println!("cargo:rerun-if-changed=game/introhost.hh");
    println!("cargo:rerun-if-changed=game/settingshost.hh");
    println!("cargo:rerun-if-changed=game/songview.hh");
    println!("cargo:rerun-if-changed=game/webhost.hh");
    println!("cargo:rerun-if-changed=game/song_fwd.hh");
    for path in bridges {
        println!("cargo:rerun-if-changed={path}");
    }
}
