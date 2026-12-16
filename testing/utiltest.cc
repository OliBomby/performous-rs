#include "common.hh"

#include "performous-core/src/catalog.rs.h"
#include <algorithm>
#include <ctime>

TEST(UnitTest_Utils, clamp) {
	EXPECT_EQ(0.0, std::clamp(-1.0, 0.0, 1.0));
	EXPECT_EQ(0.5, std::clamp(0.5, 0.0, 1.0));
	EXPECT_EQ(1.0, std::clamp(2.0, 0.0, 1.0));
}

TEST(UnitTest_Utils, timeFormat) {
	auto const time = std::int64_t{7260};
	auto timeFormat = [](std::int64_t when, rust::Str pattern, bool utc) {
		return std::string(catalog::format_date(when, pattern, utc));
	};

	EXPECT_EQ("01/01/70 02:01", timeFormat(time, "%D %R", true));
	EXPECT_EQ("02:01:00 1970-01-01", timeFormat(time, "%T %F", true));

	EXPECT_EQ("01/01/70 02:01", timeFormat(time, "%m/%d/%y %H:%M", true));
	EXPECT_EQ("02:01:00 1970-01-01", timeFormat(time, "%H:%M:%S %Y-%m-%d", true));
	EXPECT_EQ("02:01:00 1970-01-01", timeFormat(time, "%X %Y-%m-%d", true));
}

TEST(UnitTest_Utils, numericUtcScoreDatesMatchTheNativeCalendar) {
	for (std::int64_t seconds : {0LL, 951782400LL, 2147483647LL, 4107542399LL, 4107542400LL, 9223372036LL}) {
		if (sizeof(std::time_t) < 8 && seconds > 2147483647LL) continue;
		auto time = static_cast<std::time_t>(seconds);
		auto fields = std::gmtime(&time);
		ASSERT_NE(fields, nullptr);
		char reference[64]{};
		ASSERT_NE(std::strftime(reference, sizeof(reference), "%Y-%m-%d %H:%M:%S", fields), 0u);
		EXPECT_EQ(reference, std::string(catalog::format_date(seconds, "%F %T", true)));
	}
}

TEST(UnitTest_Utils, classicScoreDateNamesAndIsoWeeks) {
	EXPECT_EQ("Thu Jan  1 02:01:00 1970", std::string(catalog::format_date(7260, "%c", true)));
	EXPECT_EQ("2020-W53-5", std::string(catalog::format_date(1609459200, "%G-W%V-%u", true)));
}

TEST(UnitTest_Utils, scoreDatesMatchTheNativeLocale) {
	for (std::time_t seconds : {7260, 951782400, 1711846800, 1730613600, 2147483647}) {
		for (auto pattern : {"%H:%M %d.%m.%Y", "%H:%M %m/%d/%Y ", "%Y-%m-%d %H:%M", "%%  Date"}) {
			auto fields = std::localtime(&seconds);
			ASSERT_NE(fields, nullptr);
			char reference[64]{};
			ASSERT_NE(std::strftime(reference, sizeof(reference), pattern, fields), 0u);
			EXPECT_EQ(reference, std::string(catalog::format_date(seconds, pattern, false)));
		}
	}
}
