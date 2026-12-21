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
set(rust_args --no-default-features --features desktop-sdl,portaudio,aubio,pangocairo,libwebp)
# Older librsvg uses integer dimensions and the legacy Cairo renderer.
pkg_check_modules(rust_svg QUIET IMPORTED_TARGET librsvg-2.0>=2.52)
if(rust_svg_FOUND)
    list(APPEND rust_args --features librsvg-rebind)
else()
    set(legacy_svg LibRSVG)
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
if(ENABLE_WEBSERVER)
    list(APPEND rust_args --features webserver)
endif()
include(PerformousLibcxx)
performous_uses_libcxx(use_libcxx)
if(PERFORMOUS_NATIVE_STDLIB)
    list(APPEND rust_args --features native-compat)
elseif(use_libcxx)
    list(APPEND rust_env "PERFORMOUS_LIBCXX=1")
    performous_libcxx_sort(legacy_sort)
    if(legacy_sort)
        list(APPEND rust_env "PERFORMOUS_LIBCXX_LEGACY=1")
    endif()
elseif(CMAKE_C_COMPILER_ID STREQUAL "GNU" AND CMAKE_C_COMPILER_VERSION VERSION_LESS 11)
    list(APPEND rust_env "PERFORMOUS_GNU_LEGACY=1")
endif()
# Preprocess the C library headers with the target C compiler.
if(UNIX AND NOT CMAKE_CROSSCOMPILING)
    list(APPEND rust_env "CC=${CMAKE_C_COMPILER}")
    if(CMAKE_CXX_COMPILER_LOADED)
        list(APPEND rust_env "CXX=${CMAKE_CXX_COMPILER}")
    endif()
endif()
if(MINGW)
    # rustc looks for the target-prefixed dlltool on PATH when importing
    # Windows APIs. A cross toolchain may only be known to CMake.
    if(CMAKE_HOST_UNIX AND CMAKE_DLLTOOL)
        get_filename_component(mingw_bin "${CMAKE_DLLTOOL}" DIRECTORY)
        list(APPEND rust_env "PATH=${mingw_bin}:$ENV{PATH}")
    endif()
    if(CMAKE_SIZEOF_VOID_P EQUAL 4)
        set(rust_target i686-pc-windows-gnu)
    else()
        set(rust_target x86_64-pc-windows-gnu)
    endif()
    # MXE and other toolchains can add a suffix to the dlltool name.
    if(CMAKE_HOST_UNIX AND CMAKE_DLLTOOL AND NOT CMAKE_DLLTOOL MATCHES "/(x86_64|i686)-w64-mingw32-dlltool$")
        list(APPEND rust_args --config "target.${rust_target}.rustflags=['-Cdlltool=${CMAKE_DLLTOOL}']")
    endif()
    string(REPLACE "-" "_" rust_env_target "${rust_target}")
    list(APPEND rust_targets ${rust_target})
    list(APPEND rust_args --target ${rust_target})
    set(rust_output "${rust_dir}/${rust_target}/release")
    list(APPEND rust_env
        "CC_${rust_env_target}=${CMAKE_C_COMPILER}"
        "AR_${rust_env_target}=${CMAKE_AR}")
    if(CMAKE_CXX_COMPILER_LOADED)
        list(APPEND rust_env "CXX_${rust_env_target}=${CMAKE_CXX_COMPILER}")
    endif()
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
# Both targets share Cargo's dependency cache. Save the selected archive
# before Cargo replaces it with the other feature set. Only the test target
# asks for the native fixtures, even in a test-enabled build tree.
set(rust_inputs Cargo.toml Cargo.lock build.rs crates/shared-types/Cargo.toml
    crates/shared-types/src/lib.rs cmake/icu.c cmake/av_version.c cmake/msvc.c cmake/mingw_time.c ${rust_sources})
set(compat_inputs cmake/stdlib.cpp cmake/compat/mixorder.hh cmake/compat/order.hh)
if(PERFORMOUS_NATIVE_STDLIB)
    list(APPEND rust_inputs ${compat_inputs})
endif()
set(rust_build "${CMAKE_COMMAND}" -E env ${rust_env} "${CARGO_EXECUTABLE}"
    build --lib --locked --release --target-dir "${rust_dir}" ${rust_args})
set(rust_game "${rust_dir}/game/${rust_name}")
add_custom_command(OUTPUT "${rust_game}" "${rust_main}"
    COMMAND ${rust_build}
    ${rust_merge}
    COMMAND "${CMAKE_COMMAND}" -E env ${rust_env} "PERFORMOUS_BUILD=${rust_settings}" "${CMAKE_COMMAND}"
        "-Dcompiler=${RUSTC_EXECUTABLE}" "-Dsource=${main_source}" "-Dmain=${rust_main}"
        "-Dtargets=${rust_targets}" "-Dcargo_dir=${rust_dir}" "-Dlipo=${CMAKE_LIPO}"
        -P "${main_script}"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${rust_dir}/game"
    COMMAND "${CMAKE_COMMAND}" -E copy "${rust_lib}" "${rust_game}"
    WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
    DEPENDS "${main_script}" "${main_source}" "${rust_settings}" ${rust_inputs}
    COMMENT "Building Performous Rust desktop game"
    VERBATIM)
add_custom_target(performous_cargo DEPENDS "${rust_game}" "${rust_main}")
add_library(performous_core INTERFACE)
add_library(performous_game INTERFACE)
add_dependencies(performous_game performous_cargo)
target_link_libraries(performous_game INTERFACE "${rust_game}" performous_core)

if(BUILD_TESTS STREQUAL "AUTO" OR BUILD_TESTS STREQUAL "ON")
    set(fixture_lib "${rust_dir}/testing/${rust_name}")
    set(fixture_sources testing/controllerhost.hh testing/controllerfilter.cc
        testing/articleexpression.hh testing/songloader.hh testing/shaderhost.hh
        testing/encodinghost.hh testing/logplatform.hh testing/codec.hh testing/application.hh testing/streamhost.hh
        testing/capture.hh testing/framehost.hh testing/scorehost.hh testing/settingshost.hh testing/texturedecode.hh)
    # List generated headers so Ninja follows ABI changes in existing trees.
    set(bridge_headers)
    foreach(bridge textures cli/exception encoding playback devices input catalog shader display
            settings/locale image cli game settings assets database charts library browser scores fixtures logging)
        list(APPEND bridge_headers "${rust_dir}/cxxbridge/performous-core/src/${bridge}.rs.h")
    endforeach()
    add_custom_command(OUTPUT "${fixture_lib}"
        BYPRODUCTS ${bridge_headers}
        COMMAND ${rust_build} --features native-tests
        ${rust_merge}
        COMMAND "${CMAKE_COMMAND}" -E make_directory "${rust_dir}/testing"
        COMMAND "${CMAKE_COMMAND}" -E copy "${rust_lib}" "${fixture_lib}"
        WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}"
        DEPENDS performous_cargo "${rust_game}" ${rust_inputs} ${compat_inputs} ${fixture_sources}
        COMMENT "Building Rust core with native comparison fixtures"
        VERBATIM)
    add_custom_target(performous_fixture_cargo DEPENDS "${fixture_lib}")
    add_library(performous_fixtures INTERFACE)
    add_dependencies(performous_fixtures performous_fixture_cargo)
    target_include_directories(performous_fixtures SYSTEM INTERFACE "${rust_dir}/cxxbridge")
    target_include_directories(performous_fixtures INTERFACE "${CMAKE_SOURCE_DIR}/testing")
    target_link_libraries(performous_fixtures INTERFACE "${fixture_lib}" performous_core)
endif()

target_link_libraries(performous_core INTERFACE PkgConfig::rust_text ICU::uc ICU::data ICU::i18n ${Fontconfig_LIBRARIES} ${CMAKE_DL_LIBS})
if(PortMidi_FOUND)
    target_link_libraries(performous_core INTERFACE ${PortMidi_LIBRARIES})
endif()
if(rust_svg_FOUND)
    target_link_libraries(performous_core INTERFACE PkgConfig::rust_svg)
endif()
# CMake links the Rust static library. Carry its platform dependencies
# reported by rustc --print native-static-libs to both desktop targets.
if(WIN32)
    target_link_libraries(performous_core INTERFACE ws2_32 userenv bcrypt ntdll advapi32 synchronization dbghelp)
elseif(APPLE)
    target_link_libraries(performous_core INTERFACE iconv)
else()
    target_link_libraries(performous_core INTERFACE m)
endif()
