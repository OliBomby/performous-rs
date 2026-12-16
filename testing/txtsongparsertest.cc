#include "common.hh"

#include "chartfixture.hh"

#include <cmath>
#include <fstream>

namespace {
    // Real UltraStar TXT content (trimmed), from a representative karaoke song file:
    // BPM 240, GAP 14150ms, so the first note should begin at ~14.15s.
    const std::string TXT_CONTENT =
        "#TITLE:Holiday\n"
        "#ARTIST:Weezer\n"
        "#MP3:Weezer - Holiday.m4a\n"
        "#BPM:240\n"
        "#GAP:14150\n"
        ": 0 2 10 Let's \n"
        ": 3 3 15 go \n"
        "- 37\n"
        ": 40 2 14 You \n"
        "E\n";

    // A compact duet excerpt, structurally modeled on a real multi-singer karaoke file
    // (DUETSINGERP1/P2 tags plus "P 1"/"P 2" blocks).
    const std::string DUET_TXT_CONTENT =
        "#TITLE:Prisoner\n"
        "#ARTIST:Miley Cyrus and Dua Lipa\n"
        "#MP3:Prisoner.mp3\n"
        "#BPM:253.37\n"
        "#GAP:4257.0\n"
        "#DUETSINGERP1:Miley Cyrus\n"
        "#DUETSINGERP2:Dua Lipa\n"
        "P 1\n"
        ": 0 2 5 Pris\n"
        ": 4 2 5 on\n"
        ": 7 5 3 er\n"
        "- 20\n"
        "P 2\n"
        ": 20 2 6 Strung\n"
        ": 24 3 6  out\n"
        "- 40\n"
        "E\n";

    // Makes a Song whose referenced BGMUSIC file actually exists on disk, since the TXT reader
    // flags PARSERERROR when it doesn't (see missing_audio_file_flags_parser_error below).
    Song makeSongWithAudio(std::string const& mp3Name) {
        auto dir = fs::temp_directory_path() / "performous_txtsongparser_test";
        fs::create_directories(dir);
        std::ofstream(dir / mp3Name, std::ios::binary) << "fake audio data";

        auto song = library::empty_chart(std::rand());
        setSource(song, dir, dir / "song.txt");
        return song;
    }
}

// Each pass needs to recover GAP from the source independently.
TEST(UnitTest_TxtSongParser, two_pass_load_recovers_gap_after_header_only_pass) {
    Song song = makeSongWithAudio("Weezer - Holiday.m4a");

    parseChart(song, charts::Format::Txt, TXT_CONTENT);
    ASSERT_EQ(library::LoadStatus::Header, song.status);
    EXPECT_EQ("Holiday", std::string(song.info.title));
    EXPECT_EQ("Weezer", std::string(song.info.artist));

    parseChart(song, charts::Format::Txt, TXT_CONTENT);
    ASSERT_EQ(library::LoadStatus::Full, song.status);

    auto const& notes = song.vocals.at_index(song.vocals.resolve("Vocals")).line.notes;
    ASSERT_FALSE(notes.empty());
    // GAP:14150 means the first note should begin at ~14.15s, not 0s (which is what it would be if
    // the recovered gap were lost between the two passes).
    EXPECT_NEAR(14.15, notes.front().begin, 0.01);
}

TEST(UnitTest_TxtSongParser, missing_audio_file_flags_parser_error) {
    auto song = library::empty_chart(std::rand());
    setSource(song, fs::temp_directory_path(), fs::temp_directory_path() / "song.txt"); // music file below is never created on disk

    parseChart(song, charts::Format::Txt, TXT_CONTENT);

    EXPECT_EQ(library::LoadStatus::ParserError, song.status);
}

TEST(UnitTest_TxtSongParser, duet_singers_are_merged_into_together_track) {
    Song song = makeSongWithAudio("Prisoner.mp3");

    parseChart(song, charts::Format::Txt, DUET_TXT_CONTENT);
    parseChart(song, charts::Format::Txt, DUET_TXT_CONTENT);
    ASSERT_EQ(library::LoadStatus::Full, song.status);

    ASSERT_TRUE(song.vocals.tracks.size() > 1);
    auto const& duet = song.vocals.at_index(song.vocals.resolve("Both singers"));
    // Notes from both P1 and P2 blocks should have been merged into the combined track.
    EXPECT_GE(duet.line.notes.size(), 4u);
}

TEST(UnitTest_TxtSongParser, replay_rebuilds_lyrics_after_dropping_notes) {
    auto song = makeSongWithAudio("Weezer - Holiday.m4a");
    parseChart(song, charts::Format::Txt, TXT_CONTENT);
    for (unsigned take = 0; take < 3; ++take) {
        parseChart(song, charts::Format::Txt, TXT_CONTENT);
        ASSERT_EQ(library::LoadStatus::Full, song.status);
        auto& track = song.vocals.at_index(song.vocals.resolve("Vocals"));
        ASSERT_FALSE(track.line.notes.empty());
        EXPECT_EQ(std::string(track.line.syllable(0)), "Let's ");
        // Stars are owned and tested by the Rust singing session.
        song.drop_notes();
        ASSERT_EQ(library::LoadStatus::Header, song.status);
        EXPECT_TRUE(track.line.notes.empty());
        EXPECT_TRUE(track.line.text.empty());
    }
}
