#include "game/configuration.hh"
#include "game/song.hh"
#include "performous-core/src/fixtures.rs.h"
#include "game/unicode.hh"
#include <gtest/gtest.h>
#include <unicode/ucol.h>

TEST(Profiles, FilterMatchesAccentsAndRestoresSelection) {
	UErrorCode error = U_ZERO_ERROR;
	UnicodeUtil::Collator collator(ucol_open("en", &error), &ucol_close);
	ASSERT_TRUE(collator && U_SUCCESS(error));
	ucol_setStrength(collator.get(), UCOL_PRIMARY);
	collator.swap(UnicodeUtil::m_searchCollator);
	auto players = profiles::new_profiles();
	rust::Vec<saved::Player> people;
	people.push_back({4, true, "Cat", ""});
	people.push_back({5, true, "André", ""});
	people.push_back({6, true, "Andrea", ""});
	players->load(std::move(people), *config.live);
	auto entry = profiles::score_entry();
	players->advance(1);
	const std::uint8_t name[] = {'A', 'N', 'D', 'R', 'E'};
	entry->type_name(*players, chartLocale(), {name, sizeof(name)}, false);
	EXPECT_EQ(players->count(), 2u);
	EXPECT_EQ(std::string(players->current_name()), "André");
	players->advance(-1);
	for (std::size_t i = 0; i < sizeof(name); ++i)
		entry->type_name(*players, chartLocale(), {}, true);
	EXPECT_EQ(players->count(), 3u);
	EXPECT_EQ(std::string(players->current_name()), "Andrea");
	collator.swap(UnicodeUtil::m_searchCollator);
}
