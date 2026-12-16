#include "game/configuration.hh"
#include "game/song.hh"
#include "performous-core/src/fixtures.rs.h"
#include "game/unicode.hh"
#include <gtest/gtest.h>

TEST(Profiles, FilterMatchesAccentsAndRestoresSelection) {
	icu::ErrorCode error;
	std::unique_ptr<icu::RuleBasedCollator> collator(
		dynamic_cast<icu::RuleBasedCollator*>(icu::Collator::createInstance(icu::Locale::getEnglish(), error)));
	ASSERT_TRUE(collator && !error.isFailure());
	collator->setStrength(icu::Collator::PRIMARY);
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
