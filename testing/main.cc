#include "../game/log.hh"
#include "config.hh"

#include <gtest/gtest.h>

int main(int argc, char** argv) {
	auto log = logging::start_test_log(PACKAGE, VERSION, LogLevel::Error);
	testing::InitGoogleTest(&argc, argv);
	return RUN_ALL_TESTS();
}
