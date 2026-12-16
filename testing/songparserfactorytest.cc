#include "common.hh"

#include "game/assets.hh"
#include "game/configuration.hh"
#include "chartfixture.hh"

#include <fstream>

namespace {
    // Real UltraStar TXT content (trimmed), from a representative karaoke song file.
    const std::string TXT_CONTENT =
        "#VERSION:1.2.0\n"
        "#TITLE:Holiday\n"
        "#ARTIST:Weezer\n"
        "#LANGUAGE:English\n"
        "#MP3:Weezer - Holiday.m4a\n"
        "#BPM:240\n"
        "#GAP:14150\n"
        ": 0 2 10 Let's \n"
        ": 3 3 15 go \n"
        "- 37\n"
        "E\n";

    // Real Frets on Fire song.ini content (trimmed), from a Rock Band-style song folder.
    const std::string INI_CONTENT =
        "[song]\n"
        "name = Pinball Wizard\n"
        "artist = The Who\n"
        "album = Tommy\n"
        "genre = Classic Rock\n"
        "year = 1969\n"
        "video = video-example.webm\n"
        "video_start_time = -3700\n"
        "preview_start_time = 16000\n";

    // Real StepMania SM content (trimmed), from an actual .sm chart file.
    const std::string SM_CONTENT =
        "#TITLE:Charlie bit me - auto tuned;\n"
        "#ARTIST:Unknown artist;\n"
        "#MUSIC:Charlie bit me Auto-Tuned.mp3;\n"
        "#OFFSET:-0.152;\n"
        "#BPMS:0.000=152.000;\n"
        "#STOPS:;\n"
        "#NOTES:\n"
        "     dance-single:\n"
        "     :\n"
        "     Challenge:\n"
        "     7:\n"
        "     0.899,0.844,0.720,0.360,0.288:  // measure 1\n"
        "0010\n"
        "0100\n"
        "1000\n"
        "0100\n"
        ";\n";

    // Minimal SingStar XML content: just enough to satisfy xmlCheck's "<?" sniff.
    const std::string XML_CONTENT = "<?xml version=\"1.0\"?><MELODY></MELODY>";

    fs::path writeTempSongFile(std::string const& filename, std::string const& content) {
        // CTest can run the three song.ini cases in parallel. Each one
        // must read the bytes it wrote, including the leading comment.
        auto dir = fs::temp_directory_path() / "performous_songparser_test"
            / testing::UnitTest::GetInstance()->current_test_info()->name();
        fs::create_directories(dir);
        auto path = dir / filename;
        std::ofstream(path, std::ios::binary) << content;
        return path;
    }

    Song makeSong(std::string const& filename, std::string const& content) {
        auto path = writeTempSongFile(filename, content);
        auto song = library::empty_chart(std::rand());
        setSource(song, path.parent_path(), path);
        return song;
    }
}

TEST(UnitTest_SongParserFactory, detects_txt) {
    Song song = makeSong("holiday.txt", TXT_CONTENT);
    auto source = readChart(song);

    EXPECT_EQ(charts::Format::Txt, song.format);
    EXPECT_EQ(charts::Format::Txt, source.format);
    EXPECT_FALSE(source.bytes.empty());
}

TEST(UnitTest_SongParserFactory, detects_ini) {
    Song song = makeSong("song.ini", INI_CONTENT);
    auto source = readChart(song);

    EXPECT_EQ(charts::Format::Ini, song.format);
    EXPECT_EQ(charts::Format::Ini, source.format);
    EXPECT_FALSE(source.bytes.empty());
}

// iniCheck() matches [song] against the whole multi-line file buffer, so it can't lean on regex
// multiline mode (^/$ matching at line boundaries) to find it — MSVC's std::regex accepts the
// multiline flag but doesn't actually implement it, so a regex relying on it would only ever find
// [song] if it were literally the first and last thing in the file. Put [song] after a leading
// comment line, with real content both before and after it, to pin that down on every platform.
TEST(UnitTest_SongParserFactory, detects_ini_with_song_header_not_at_start_or_end_of_file) {
    Song song = makeSong("song.ini", "; exported by some editor\n" + INI_CONTENT);
    auto source = readChart(song);

    EXPECT_EQ(charts::Format::Ini, song.format);
    EXPECT_EQ(charts::Format::Ini, source.format);
    EXPECT_FALSE(source.bytes.empty());
}

TEST(UnitTest_SongParserFactory, detects_sm) {
    Song song = makeSong("test.sm", SM_CONTENT);
    auto source = readChart(song);

    EXPECT_EQ(charts::Format::Sm, song.format);
    EXPECT_EQ(charts::Format::Sm, source.format);
    EXPECT_FALSE(source.bytes.empty());
}

TEST(UnitTest_SongParserFactory, detects_xml) {
    Song song = makeSong("notes.xml", XML_CONTENT);
    auto source = readChart(song);

    EXPECT_EQ(charts::Format::Xml, song.format);
    EXPECT_EQ(charts::Format::Xml, source.format);
    EXPECT_FALSE(source.bytes.empty());
}

// SM songs look extremely similar to TXT songs structurally. Identify SM first
// or every SM song in the wild would silently get mis-parsed as TXT.
TEST(UnitTest_SongParserFactory, prefers_sm_over_txt_for_ambiguous_content) {
    Song song = makeSong("ambiguous.sm", SM_CONTENT);
    auto source = readChart(song);

    EXPECT_EQ(charts::Format::Sm, song.format);
    EXPECT_EQ(charts::Format::Sm, source.format);
}

TEST(UnitTest_SongParserFactory, rejects_content_too_small) {
    Song song = makeSong("tiny.txt", "#T:x\n");
    EXPECT_THROW(readChart(song), rust::Error);
}

TEST(UnitTest_SongParserFactory, rejects_unrecognized_content) {
    Song song = makeSong("garbage.txt", "This is just some plain prose, not a song file at all.\n");
    EXPECT_THROW(readChart(song), rust::Error);
}

TEST(UnitTest_SongParserFactory, rejects_missing_file) {
    auto song = library::empty_chart(std::rand());
    setSource(song, fs::temp_directory_path(), fs::temp_directory_path() / "does-not-exist.txt");
    EXPECT_THROW(readChart(song), rust::Error);
}

// Verify the full path from format detection to populated header fields.
TEST(UnitTest_SongParserFactory, parses_real_ini_header_fields) {
    Song song = makeSong("song.ini", INI_CONTENT);
    song.load_song(chartLocale(), library::LoadPass::Parse, false);

    EXPECT_EQ("Pinball Wizard", std::string(song.info.title));
    EXPECT_EQ("The Who", std::string(song.info.artist));
    EXPECT_EQ("Classic Rock", std::string(song.info.genre));
    EXPECT_EQ("video-example.webm", assets::path(song.video).filename().string());
}

TEST(UnitTest_SongParserFactory, source_failures_keep_line_and_visible_warning) {
    auto song = makeSong("short.txt", "#T:x\n");
    auto check = [](Song& song, unsigned line, char const* message) {
        auto filename = songFilename(song);
        library::ParseReport report{};
        EXPECT_THROW(song.read_source(chartLocale(), report), rust::Error);
        EXPECT_EQ(report.line, line);
        try {
            song.load_song(chartLocale(), library::LoadPass::Parse, false);
            FAIL() << "Invalid source accepted";
        } catch (rust::Error const& e) {
            EXPECT_EQ(songFilename(song), filename);
            EXPECT_STREQ(e.what(), message);
            EXPECT_EQ(std::string(song.warnings), message);
        }
    };
    check(song, 1, "Does not look like a song file (wrong size)");
    auto missing = makeSong("absent.txt", TXT_CONTENT);
    fs::remove(songFilename(missing));
    check(missing, 0, "Could not open song file");
}

TEST(UnitTest_SongParserFactory, removes_signature_but_preserves_the_complete_chart) {
    auto song = makeSong("signed.txt", "\xef\xbb\xbf" + TXT_CONTENT);
    auto source = readChart(song);
    ASSERT_EQ(source.format, charts::Format::Txt);
    EXPECT_EQ(std::string(source.bytes.begin(), source.bytes.end()), TXT_CONTENT);
}

TEST(UnitTest_SongParserFactory, invalid_utf8_after_signature_is_a_binary_song_warning) {
    auto song = makeSong("invalid.txt", "\xef\xbb\xbf" + TXT_CONTENT + "\xff");
    EXPECT_THROW(song.load_song(chartLocale(), library::LoadPass::Parse, false), rust::Error);
    EXPECT_EQ(std::string(song.warnings), "Does not look like a song file (binary)");
}

TEST(UnitTest_SongParserFactory, missing_reload_keeps_a_playable_chart_intact) {
    auto song = makeSong("cached.txt", TXT_CONTENT);
    song.info.title = "Old title";
    song.warnings = "old warning";
    song.status = library::LoadStatus::Full;
    auto random = song.random_index;
    ASSERT_TRUE(fs::remove(songFilename(song)));
    EXPECT_NO_THROW(song.load_song(chartLocale(), library::LoadPass::Notes, false));
    EXPECT_NO_THROW(song.load_song(chartLocale(), library::LoadPass::Reload, true));
    EXPECT_THROW(song.load_song(chartLocale(), library::LoadPass::Reload, false), rust::Error);
    EXPECT_EQ(song.status, library::LoadStatus::Full);
    EXPECT_EQ(song.random_index, random);
    EXPECT_EQ(std::string(song.info.title), "Old title");
    EXPECT_EQ(std::string(song.warnings), "old warning");
}

TEST(UnitTest_SongParserFactory, ignored_note_error_still_reaches_the_stage_warning) {
    auto song = makeSong("unavailable.txt", TXT_CONTENT);
    song.status = library::LoadStatus::Header;
    ASSERT_TRUE(fs::remove(songFilename(song)));
    EXPECT_NO_THROW(song.load_song(chartLocale(), library::LoadPass::Notes, true));
    ASSERT_FALSE(song.warnings.empty());
    auto warning = std::string(song.warnings);
    EXPECT_THROW(song.load_song(chartLocale(), library::LoadPass::Notes, false), rust::Error);
    EXPECT_EQ(std::string(song.warnings), warning + "\n" + warning);
}

namespace {
    class SongReload: public testing::Test {
        Config previous;
        void SetUp() override {
            previous.swap(config);
            auto& terms = config.live->setup_item("game/sorting_ignore");
            terms = settings::blank_item("string_list");
            terms.value.append(assets::bytes("The"));
        }
        void TearDown() override { previous.swap(config); }
    };
}

TEST_F(SongReload, headerTimestampUsesTheNativeCacheClock) {
    auto file = writeTempSongFile("clock.txt", TXT_CONTENT);
    auto song = library::empty_chart(0);
    // Header loading records the timestamp before opening the chart.
    // Only a regular file in the folder slot gets a nonzero timestamp.
    for (auto const& folder : {file, file.parent_path()}) {
        setSource(song, folder, file.parent_path() / "missing.txt");
        song.load_song(chartLocale(), library::LoadPass::Header, true);
        auto expected = folder == file ? fs::last_write_time(file).time_since_epoch().count() : 0;
        EXPECT_EQ(song.mtime, static_cast<std::int64_t>(expected));
    }
}

TEST_F(SongReload, stageLoadReportsTheMissingChartBeforeReturningToSongs) {
    auto song = library::empty_chart(0);
    EXPECT_THROW(song.load_song(chartLocale(), library::LoadPass::Notes, false), rust::Error);
    EXPECT_EQ(std::string(song.warnings), "Could not open song file");
}

TEST_F(SongReload, successful_reload_replaces_header_and_notes) {
    auto song = makeSong("updated.txt", TXT_CONTENT);
    auto folder = assets::path({song.folder.data(), song.folder.size()});
    std::ofstream(folder / "Weezer - Holiday.m4a").put('x');
    song.info.title = "Old title";
    song.warnings = "old warning";
    auto file = songFilename(song);
    ASSERT_NO_THROW(song.load_song(chartLocale(), library::LoadPass::Reload, false));
    EXPECT_EQ(songFilename(song), file);
    EXPECT_EQ(std::string(song.info.title), "Holiday");
    EXPECT_EQ(song.status, library::LoadStatus::Full);
    EXPECT_TRUE(song.warnings.empty());
    ASSERT_FALSE(song.vocals.tracks.empty());
    EXPECT_FALSE(song.vocals.tracks[0].line.notes.empty());
    EXPECT_FALSE(song.cache_header().by_title.empty());
}
