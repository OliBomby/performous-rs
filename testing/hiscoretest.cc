#include "game/assets.hh"
#include "game/configuration.hh"
#include "game/song.hh"
#include "game/unicode.hh"
#include "performous-core/src/playlist.rs.h"
#include "performous-core/src/fixtures.rs.h"
#include "performous-core/src/scores.rs.h"
#include <gtest/gtest.h>
#include <fstream>
#include <iterator>

namespace {
	class ScoreHistory: public testing::Test {
		Config original;
		bool created = false;
	  protected:
		fs::path const dir = fs::temp_directory_path() /
			("performous_history_" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
		fs::path const path = dir / "database.xml";
		// Check the bytes saved on disk independently of the XML decoder.
		std::string contents() const {
			std::ifstream file(path, std::ios::binary);
			return {std::istreambuf_iterator<char>(file), {}};
		}
		void SetUp() override {
			original.swap(config);
			config.live->setup_item("game/highscore_minimum") = settings::blank_item("uint");
			config.live->setup_item("game/highscore_minimum").set_count(2000);
			config.live->setup_item("game/difficulty") = settings::blank_item("uint");
			config.live->setup_item("game/sorting_ignore") = settings::blank_item("string_list");
			created = fs::create_directory(dir);
			ASSERT_TRUE(created);
		}
		void TearDown() override {
			original.swap(config);
			if (created) fs::remove_all(dir);
		}
	};
}

TEST_F(ScoreHistory, BrowserPanelKeepsTrackHeadingsTiesAndTimeColumns) {
	saved::Records records;
	records.players.push_back({4, true, "River", ""});
	records.songs.push_back({12, "Band", "Title", false});
	records.scores.push_back({4, 12, "Vocals", 0, 4567, 5000});
	records.scores.push_back({9, 12, "Vocals", 0, 0, 5000});
	records.scores.push_back({4, 12, "Bass", 0, 0, 2500});
	records.scores.push_back({4, 12, "Vocals", 1, 0, 8000});
	records.save(assets::bytes(path.u8string()));
	{
		auto database = highscores::open_store(assets::bytes(path.u8string()), chartLocale());
		auto song = library::share_chart(library::empty_chart(std::rand()));
		song->draft().info.artist = "Band";
		song->draft().info.title = "Title";
		song->draft().collate(assets::bytes("Band"), assets::bytes("Title"), {});
		auto playing = playlist::now_playing();
		playing->select_song(*song);
		auto scores = [&] { return profiles::ScoreFixture{*database, *playing, chartLocale()}; };
		EXPECT_FALSE(scores().post_scores());
		EXPECT_EQ(database->history().live_panel(*song, chartLocale(), 0, "%%  Date"),
			"Bass:\n      2500\tRiver\n\nVocals:\n      5000\tRiver \t%\t\tDate\n"
			"      5000\tUnknown player ID: 9\n\n");
		EXPECT_EQ(database->history().live_top(*song, 0), 5000u);
		EXPECT_EQ(database->history().live_count(*song, 0), 3u);
		playing->begin_entry();
		EXPECT_FALSE(scores().qualifies());
		EXPECT_FALSE(scores().submit(*profiles::score_entry()));
		EXPECT_EQ(database->history().live_count(*song, 0), 3u);
		auto other = library::share_chart(library::empty_chart(std::rand()));
		EXPECT_TRUE(database->history().live_panel(*other, chartLocale(), 0, "").empty());
	}
	auto restored = saved::decode(contents());
	ASSERT_EQ(restored.scores.size(), 4u);
	EXPECT_EQ(restored.scores[0].level, 1u);
	EXPECT_EQ(restored.scores[1].player, 4u);
	EXPECT_EQ(restored.scores[2].player, 9u);
}

TEST_F(ScoreHistory, RewritesLegacyPlayerNamesInUtf8) {
	{
		std::ofstream out(path, std::ios::binary);
		out << "<?xml version=\"1.0\" encoding=\"windows-1252\"?>\n"
		       "<performous><players><player name=\"R\xe9mi \x80\" id=\"1\"/>"
		       "</players></performous>";
	}
	{
		auto database = highscores::open_store(assets::bytes(path.u8string()), chartLocale());
		database->save();
	}
	auto restored = saved::decode(contents());
	ASSERT_EQ(restored.players.size(), 1u);
	EXPECT_EQ(std::string(restored.players[0].name), "R\xc3\xa9mi \xe2\x82\xac");
}

TEST_F(ScoreHistory, FailedRestoreProtectsTheOriginalDatabase) {
	saved::Records records;
	records.players.push_back({1, true, "Player", ""});
	records.songs.push_back({2, "Artist", "Title", false});
	records.scores.push_back({1, 2, "Vocals", 0, 0, 10001});
	records.save(assets::bytes(path.u8string()));
	auto original = contents();
	{
		auto database = highscores::open_store(assets::bytes(path.u8string()), chartLocale());
		database->save();
	}
	EXPECT_EQ(contents(), original);
}

TEST_F(ScoreHistory, NewDatabasePersistsLiveCatalogAndBrokenState) {
	{
		auto database = highscores::open_store(assets::bytes(path.u8string()), chartLocale());
		auto song = library::share_chart(library::empty_chart(std::rand()));
		song->draft().info.artist = "Band";
		song->draft().info.title = "Title";
		song->draft().collate(assets::bytes("Band"), assets::bytes("Title"), {});
		auto playing = playlist::now_playing();
		playing->select_song(*song);
		auto scores = [&] { return profiles::ScoreFixture{*database, *playing, chartLocale()}; };
		EXPECT_FALSE(scores().post_scores());
		scores().mark_broken(true);
	}
	auto restored = saved::decode(contents());
	ASSERT_EQ(restored.songs.size(), 1u);
	EXPECT_TRUE(restored.songs[0].broken);
	EXPECT_EQ(restored.songs[0].id, 0u);
}
