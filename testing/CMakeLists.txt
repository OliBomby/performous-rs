cmake_minimum_required(VERSION 3.24)
include(GoogleTest)

set(SOURCE_FILES
	"cameratest.cc"
	"chartlocale.cc"
	"decoderreadertest.cc"
	"hiscoretest.cc"
	"launchtest.cc"
	"shaderhosttest.cc"
	"streamhosttest.cc"
	"playerstest.cc"
	"songitemstest.cc"
	"songparserfactorytest.cc"
	"smsongparsertest.cc"
	"txtsongparsertest.cc"
	"utiltest.cc"
	"unicodetest.cc"
	"xmlsongparsertest.cc"
	"imagetypetest.cc"
	"texturejobqueuetest.cc"

	"main.cc"
)
set(GAME_SOURCES
	"log.cc"
)

if(BUILD_TESTS STREQUAL "ON")
    find_package(GTest REQUIRED)
    if(NOT TARGET GTest::gmock)
        message(FATAL_ERROR "BUILD_TESTS=ON requires GoogleMock in addition to GoogleTest")
    endif()
endif()

configure_file(config.hh.in config.hh @ONLY)
message(STATUS "Testing enabled: Building test host")

add_executable(performous_test ${SOURCE_FILES} ${GAME_SOURCES})
target_link_libraries(performous_test PRIVATE performous_fixtures GTest::gtest GTest::gmock)
if(AVDevice_LIBRARY AND (ENABLE_WEBCAM OR ENABLE_WEBCAM STREQUAL "AUTO"))
	target_compile_definitions(performous_test PRIVATE USE_AVDEVICE SAVE_WEBCAM_VIDEO)
endif()
target_compile_definitions(performous_test PRIVATE REPLAY_DIR="${CMAKE_CURRENT_SOURCE_DIR}/replays")

target_include_directories(performous_test PRIVATE ".." "${CMAKE_CURRENT_BINARY_DIR}")

if(PERFORMOUS_WERROR)
	target_compile_options(performous_test PUBLIC ${PERFORMOUS_WERROR_FLAG})
endif()

if(APPLE)
	target_link_libraries(performous_test PRIVATE "-framework CoreFoundation")
endif()

gtest_discover_tests(performous_test PROPERTIES TEST_DISCOVERY_TIMEOUT 30)

# The test host starts the real desktop logger before GoogleTest runs.
# Directories at the log paths simulate unavailable files even as root.
set(blocked_logs "${CMAKE_CURRENT_BINARY_DIR}/blocked-logs")
file(MAKE_DIRECTORY "${blocked_logs}/infolog.txt" "${blocked_logs}/profiler.txt")
add_test(NAME Logging.StartupWithUnavailableFiles
	COMMAND performous_test --gtest_list_tests
	WORKING_DIRECTORY "${blocked_logs}")

# Media formats
foreach(lib ${legacy_svg} AVFormat SWResample SWScale WebP)
	find_package(${lib} ${${lib}_REQUIRED_VERSION} REQUIRED)
	message(STATUS "${lib} includes: ${${lib}_INCLUDE_DIRS}")
	target_include_directories(performous_test SYSTEM PRIVATE ${${lib}_INCLUDE_DIRS})
endforeach(lib)
