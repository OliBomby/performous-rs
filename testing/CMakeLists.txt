cmake_minimum_required(VERSION 3.24)
include(GoogleTest)

set(SOURCE_FILES
	"cameratest.cc"
	"decoderreadertest.cc"
	"fixednotegraphscalertest.cc"
	"hiscoretest.cc"
	"launchtest.cc"
	"shaderhosttest.cc"
	"streamhosttest.cc"
	"midifiletest.cc"
	"notegraphscalerfactorytest.cc"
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
	"stubs.cc"
)
# Exercise the same no-device adapter as Cargo's recorded input tests.
set_source_files_properties("../game/controllers.cc" PROPERTIES COMPILE_DEFINITIONS PERFORMOUS_CORE_ONLY)
set(GAME_SOURCES
	"../game/controllers.cc"
	"../game/tempo.cc"
	"../game/ffmpeg.cc"
	"../game/fonts.cc"
	"../game/fs.cc"
	"../game/image.cc"
	"../game/log.cc"
	"../game/platform.cc"

	"../game/i18n.cc"
	"../game/songparser.cc"
	"../game/unicode.cc"
)

set(GTEST_REQUIRED "")

if(BUILD_TESTS STREQUAL "ON")
	set(GTEST_REQUIRED "REQUIRED")
endif()

find_package(GTest ${GTEST_REQUIRED})

if(GTest_FOUND)
	message(STATUS "Testing enabled: Building test host")

	set(SOURCES ${SOURCE_FILES} ${HEADER_FILES} ${GAME_SOURCES})

	add_executable(performous_test ${SOURCES})
	target_link_libraries(performous_test PRIVATE performous_core)
	target_compile_definitions(performous_test PRIVATE REPLAY_DIR="${CMAKE_CURRENT_SOURCE_DIR}/replays")

	find_package(Boost 1.70 CONFIG REQUIRED COMPONENTS locale)
	target_link_libraries(performous_test PRIVATE Boost::boost Boost::locale)

	find_package(fmt 8.1 REQUIRED CONFIG)
	target_link_libraries(performous_test PRIVATE fmt::fmt)

	find_package(ICU 65 REQUIRED uc data i18n io)
	target_link_libraries(performous_test PRIVATE ICU::uc ICU::data ICU::i18n ICU::io)


	find_package(Ced REQUIRED)
	target_link_libraries(performous_test PRIVATE ced aubio)

	find_package(Json REQUIRED)
	target_include_directories(performous_test SYSTEM PRIVATE ${Json_INCLUDE_DIRS})

	target_link_libraries(performous_test PRIVATE GTest::gtest GTest::gtest_main GTest::gmock)

	target_compile_definitions(performous_test PRIVATE FMT_USE_CONSTEXPR)
	target_link_libraries(performous_test PRIVATE fmt::fmt)

	target_include_directories(performous_test PRIVATE ".." "../game" "${Performous_BINARY_DIR}/game")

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
	foreach(lib PangoCairo Fontconfig LibRSVG AVFormat SWResample SWScale ZLIB JPEG WebP)
		find_package(${lib} ${${lib}_REQUIRED_VERSION} REQUIRED)
		message(STATUS "${lib} includes: ${${lib}_INCLUDE_DIRS}")
		target_include_directories(performous_test SYSTEM PRIVATE ${${lib}_INCLUDE_DIRS})
		target_link_libraries(performous_test PRIVATE ${${lib}_LIBRARIES})
	endforeach(lib)


else()
	message(STATUS "Testing disabled: Package gtest missing")
endif()
