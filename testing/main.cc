#include "performous-core/src/logging.rs.h"
#include "config.hh"

#include <gtest/gtest.h>

int main(int argc, char** argv) {
	auto log = logging::start_test_log(PACKAGE, VERSION, logging::Level::Error);
	testing::InitGoogleTest(&argc, argv);
	return RUN_ALL_TESTS();
}
