find_package(PkgConfig REQUIRED)
find_package(Fontconfig REQUIRED)
find_package(ICU 65 REQUIRED uc data i18n)
pkg_check_modules(rust_text REQUIRED IMPORTED_TARGET pangocairo>=1.40 cairo-gobject gio-2.0)
find_program(CARGO_EXECUTABLE cargo HINTS "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin" REQUIRED)
find_program(RUSTC_EXECUTABLE rustc HINTS "$ENV{HOME}/.cargo/bin" "$ENV{USERPROFILE}/.cargo/bin" REQUIRED)
set(rust_targets)

set(rust_dir "${CMAKE_BINARY_DIR}/cargo")
set(rust_output "${rust_dir}/release")
set(rust_name "${CMAKE_STATIC_LIBRARY_PREFIX}performous_core${CMAKE_STATIC_LIBRARY_SUFFIX}")
set(rust_archives)
set(rust_merge)
set(rust_env "CARGO_TARGET_DIR=${rust_dir}" "PERFORMOUS_DESKTOP=1" "PERFORMOUS_ICU_INCLUDE=${ICU_INCLUDE_DIR}")
# Activating MIDI hardware (e-drums with USB/MIDI connection)
set(ENABLE_MIDI AUTO CACHE STRING "Use midi hardware (e-drums with USB/MIDI connection)")
set_property(CACHE ENABLE_MIDI PROPERTY STRINGS AUTO ON OFF)
if("AUTO" STREQUAL "${ENABLE_MIDI}")
	# Midi support not requested explicitly, best effort try to find it
	find_package(PortMidi QUIET)
	if(PortMidi_FOUND)
		message(STATUS "MIDI I/O support: Enabled (automatically found)")
	else()
		message(STATUS "MIDI I/O support: Disabled (libportmidi not found)")
	endif()
elseif(ENABLE_MIDI)
	# Midi support explicitly requested, make it mandatory
	find_package(PortMidi REQUIRED)
	message(STATUS "MIDI I/O support: Enabled (explicitly enabled)")
else()
	# Midi support explicitly disabled
	message(STATUS "MIDI I/O support: Disabled (explicitly disabled)")
endif()

set(rust_midi false)
if(PortMidi_FOUND)
	set(rust_midi true)
	list(APPEND rust_env "PERFORMOUS_PORTMIDI=1")
endif()

find_package(AVFormat REQUIRED)
list(APPEND rust_env "PERFORMOUS_AVUTIL_INCLUDE=${AVUtil_INCLUDE_DIR}")
# Activating webcam
set(ENABLE_WEBCAM AUTO CACHE STRING "Use webcam")
set_property(CACHE ENABLE_WEBCAM PROPERTY STRINGS AUTO ON OFF)
set(rust_webcam false)
option(SAVE_WEBCAM_VIDEO "Record the webcam to performous-webcam_out.mpg" OFF)
if(ENABLE_WEBCAM OR ENABLE_WEBCAM STREQUAL "AUTO")
	# The camera demuxers use the same libavformat and codecs as songs.
	get_filename_component(avformat_dir "${AVFormat_LIBRARY}" DIRECTORY)
	find_library(AVDevice_LIBRARY NAMES avdevice libavdevice.dll.a HINTS "${avformat_dir}")
	if(AVDevice_LIBRARY)
		set(rust_webcam true)
		list(APPEND rust_env "PERFORMOUS_AVDEVICE=1")
	elseif(NOT ENABLE_WEBCAM STREQUAL "AUTO")
		message(FATAL_ERROR "Webcam support requires FFmpeg libavdevice")
	endif()
endif()
message(STATUS "Webcam support (FFmpeg): ${rust_webcam}")

set(ENABLE_WEBSERVER AUTO CACHE STRING "Use webserver")
set_property(CACHE ENABLE_WEBSERVER PROPERTY STRINGS AUTO ON OFF)
set(rust_args --features desktop-sdl,portaudio,aubio,pangocairo,libwebp)
# Older librsvg uses integer dimensions and the legacy Cairo renderer.
pkg_check_modules(rust_svg QUIET IMPORTED_TARGET librsvg-2.0>=2.52)
if(rust_svg_FOUND)
    list(APPEND rust_args --features librsvg-rebind)
else()
    set(legacy_svg LibRSVG)
    set(legacy_svg_header game/legacy/svg.hh)
endif()
# The GTK Rust bindings use the same target pkg-config as CMake.
if(CMAKE_CROSSCOMPILING OR APPLE)
    list(APPEND rust_env "PKG_CONFIG_ALLOW_CROSS=1" "PKG_CONFIG=${PKG_CONFIG_EXECUTABLE}")
    # Ninja doesn't inherit variables set by the MinGW toolchain file.
    foreach(var PKG_CONFIG_PATH PKG_CONFIG_SYSROOT_DIR PKG_CONFIG_LIBDIR)
        if(DEFINED ENV{${var}})
            list(APPEND rust_env "${var}=$ENV{${var}}")
        endif()
    endforeach()
endif()
if(NOT ENABLE_WEBSERVER)
    list(APPEND rust_args --no-default-features)
endif()
# Use the desktop compiler for the CXX adapters too. The selected C++
# compiler determines the spelling of the FFmpeg operation names. Keep
# target-specific cross compilers (including MinGW below) independent.
if(UNIX AND NOT CMAKE_CROSSCOMPILING AND CMAKE_CXX_COMPILER)
    list(APPEND rust_env "CXX=${CMAKE_CXX_COMPILER}")
endif()
if(MINGW AND CMAKE_SIZEOF_VOID_P EQUAL 8)
    # rustc looks for the target-prefixed dlltool on PATH when importing
    # Windows APIs. A cross toolchain may only be known to CMake.
    if(CMAKE_HOST_UNIX AND CMAKE_DLLTOOL)
        get_filename_component(mingw_bin "${CMAKE_DLLTOOL}" DIRECTORY)
        list(APPEND rust_env "PATH=${mingw_bin}:$ENV{PATH}")
    endif()
    set(rust_target x86_64-pc-windows-gnu)
    list(APPEND rust_targets ${rust_target})
    list(APPEND rust_args --target ${rust_target})
    set(rust_output "${rust_dir}/${rust_target}/release")
    list(APPEND rust_env
        "CXX_x86_64_pc_windows_gnu=${CMAKE_CXX_COMPILER}"
        "AR_x86_64_pc_windows_gnu=${CMAKE_AR}")
elseif(APPLE)
    if(CMAKE_OSX_DEPLOYMENT_TARGET)
        list(APPEND rust_env "MACOSX_DEPLOYMENT_TARGET=${CMAKE_OSX_DEPLOYMENT_TARGET}")
    endif()
    # Cargo defaults to the host architecture, which can differ from the
    # requested desktop build even when only one architecture is selected.
    set(rust_archs ${CMAKE_OSX_ARCHITECTURES})
    list(REMOVE_DUPLICATES rust_archs)
    foreach(arch IN LISTS rust_archs)
        if(arch STREQUAL "arm64")
            set(rust_target aarch64-apple-darwin)
        elseif(arch STREQUAL "x86_64")
            set(rust_target x86_64-apple-darwin)
        else()
            message(FATAL_ERROR "Unsupported macOS architecture for Performous Rust core: ${arch}")
        endif()
        list(APPEND rust_targets ${rust_target})
        list(APPEND rust_args --target ${rust_target})
        set(rust_output "${rust_dir}/${rust_target}/release")
        list(APPEND rust_archives "${rust_output}/${rust_name}")
    endforeach()
    list(LENGTH rust_archives rust_count)
    if(rust_count GREATER 1)
        if(NOT CMAKE_LIPO)
            find_program(CMAKE_LIPO NAMES lipo llvm-lipo REQUIRED)
        endif()
        set(rust_output "${rust_dir}/universal")
        set(rust_merge
            COMMAND "${CMAKE_COMMAND}" -E make_directory "${rust_output}"
            COMMAND "${CMAKE_LIPO}" -create ${rust_archives} -output "${rust_output}/${rust_name}")
    else()
        set(rust_archives) # The single archive is already the primary output.
    endif()
endif()

# CMake links the same libraries for Rust and the reference. Override
# Cargo links scripts that would otherwise compile separate bundled
# copies when cross compiling or using SELF_BUILT_AUBIO.
set(library_targets ${rust_targets})
if(NOT library_targets)
    execute_process(COMMAND "${RUSTC_EXECUTABLE}" -vV OUTPUT_VARIABLE rust_version)
    string(REGEX MATCH "host: ([^ \r\n]+)" host_line "${rust_version}")
    set(library_targets "${CMAKE_MATCH_1}")
endif()
# The generated bindings use C scalar types and differ only in pointer
# width. The 64-bit macOS and Linux bindings are byte-identical.
if(CMAKE_SIZEOF_VOID_P EQUAL 8)
    set(aubio_bindings x86_64-linux-gnu_single.rs)
else()
    set(aubio_bindings x86-linux-gnu_single.rs)
endif()
foreach(triple IN LISTS library_targets)
    list(APPEND rust_args --config "target.${triple}.webp.rustc-link-lib=[]")
    list(APPEND rust_args --config "target.${triple}.aubio.rustc-env.AUBIO_BINDINGS='${aubio_bindings}'")
endforeach()

set(rust_lib "${rust_output}/${rust_name}")
set(rust_main "${rust_output}/performous-main.o")
set(main_script "${CMAKE_CURRENT_LIST_DIR}/PerformousMain.cmake")
set(main_source "${CMAKE_SOURCE_DIR}/game/main.rs")
set(rust_settings "${CMAKE_BINARY_DIR}/game/desktop.rs")
file(GLOB_RECURSE rust_sources CONFIGURE_DEPENDS "${CMAKE_SOURCE_DIR}/src/*.rs" "${CMAKE_SOURCE_DIR}/src/encoding/detector/model.bin")
# Ninja must know which headers Cargo may replace before checking the
# C++ dependency files. Otherwise it can link objects built for an older ABI.
set(bridge_list "${CMAKE_SOURCE_DIR}/src/bridges.txt")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS "${bridge_list}")
file(STRINGS "${bridge_list}" bridges)
if(NOT rust_svg_FOUND OR BUILD_TESTS STREQUAL "AUTO" OR BUILD_TESTS STREQUAL "ON")
    list(APPEND bridges src/textures.rs)
endif()
add_library(performous_core INTERFACE)
if(BUILD_TESTS STREQUAL "AUTO" OR BUILD_TESTS STREQUAL "ON")
    list(APPEND rust_args --features native-tests)
    set(fixture_sources testing/controllerhost.hh testing/controllerfilter.cc testing/articleexpression.hh testing/songloader.hh testing/shaderhost.hh testing/encodinghost.hh)
    target_include_directories(performous_core INTERFACE "${CMAKE_SOURCE_DIR}/testing")
    target_compile_definitions(performous_core INTERFACE PERFORMOUS_SCRIPTED_FRAMES)
    list(APPEND bridges src/playback.rs src/devices.rs src/input.rs src/catalog.rs src/shader.rs src/display.rs src/settings/locale.rs src/image.rs src/cli.rs src/game.rs src/settings.rs src/assets.rs src/database.rs src/charts.rs src/library.rs src/browser.rs src/scores.rs src/fixtures.rs)
elseif(WIN32 AND NOT MINGW)
    list(APPEND bridges src/browser.rs)
endif()
if((WIN32 AND NOT MINGW) OR BUILD_TESTS STREQUAL "AUTO" OR BUILD_TESTS STREQUAL "ON")
    list(APPEND bridges src/logging.rs)
endif()
set(bridge_headers)
foreach(bridge IN LISTS bridges)
    list(APPEND bridge_headers "${rust_dir}/cxxbridge/performous-core/${bridge}.h")
endforeach()
add_custom_command(OUTPUT "${rust_lib}" "${rust_main}"
    BYPRODUCTS ${bridge_headers} ${rust_archives}
    COMMAND "${CMAKE_COMMAND}" -E env ${rust_env} "${CARGO_EXECUTABLE}"
        build --lib --locked --release --target-dir "${rust_dir}" ${rust_args}
    ${rust_merge}
    COMMAND "${CMAKE_COMMAND}" -E env ${rust_env} "PERFORMOUS_BUILD=${rust_settings}" "${CMAKE_COMMAND}"
        "-Dcompiler=${RUSTC_EXECUTABLE}" "-Dsource=${main_source}" "-Dmain=${rust_main}"
        "-Dtargets=${rust_targets}" "-Dcargo_dir=${rust_dir}" "-Dlipo=${CMAKE_LIPO}"
        -P "${main_script}"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    DEPENDS "${main_script}" "${main_source}" "${rust_settings}" "${bridge_list}" Cargo.toml Cargo.lock build.rs ${fixture_sources} game/application.hh game/streamhost.hh game/mixorder.hh game/capture.hh testing/codec.hh game/framehost.hh game/logplatform.hh game/scorehost.hh game/order.hh cmake/stdlib.cpp cmake/icu.c cmake/av_version.c game/settingshost.hh game/songview.hh game/texturedecode.hh ${legacy_svg_header} ${rust_sources}
    COMMENT "Building Performous Rust desktop entry, core and bindings"
    VERBATIM)
add_custom_target(performous_cargo DEPENDS "${rust_lib}" "${rust_main}")
add_dependencies(performous_core performous_cargo)
target_include_directories(performous_core SYSTEM INTERFACE "${rust_dir}/cxxbridge")
target_link_libraries(performous_core INTERFACE "${rust_lib}" PkgConfig::rust_text ICU::uc ICU::data ICU::i18n ${Fontconfig_LIBRARIES} ${CMAKE_DL_LIBS})
if(PortMidi_FOUND)
    target_link_libraries(performous_core INTERFACE ${PortMidi_LIBRARIES})
endif()
if(rust_svg_FOUND)
    target_link_libraries(performous_core INTERFACE PkgConfig::rust_svg)
else()
    target_sources(performous_core INTERFACE "${CMAKE_SOURCE_DIR}/game/legacy/svg.cc")
endif()
# CMake links the Rust static library. Carry its platform dependencies
# reported by rustc --print native-static-libs to both desktop targets.
if(WIN32)
    target_link_libraries(performous_core INTERFACE ws2_32 userenv bcrypt ntdll advapi32 synchronization dbghelp)
elseif(APPLE)
    target_link_libraries(performous_core INTERFACE iconv)
endif()
