#include "common.hh"

#include "chartfixture.hh"

TEST(UnitTest_XmlSongParser, missing_tempo_attribute_is_a_parser_error_not_a_crash) {
	// Used to dereference the null result of get_attribute("Tempo") during the library scan.
	const std::string xml =
		"<?xml version=\"1.0\"?>\n"
		"<!--Artist: a-->\n"
		"<!--Title: b-->\n"
		"<MELODY Resolution=\"Semiquaver\"/>\n";
	auto song = library::empty_chart(std::rand());
	EXPECT_THROW(parseChart(song, charts::Format::Xml, xml), rust::Error);
}

TEST(UnitTest_XmlSongParser, duet_preserves_rests_singer_switches_and_hyphens) {
	const std::string xml = R"(<?xml version="1.0"?>
<MELODY Resolution="Semiquaver" Tempo="120">
<!--Artist: Test--><!--Title: Song-->
<TRACK Name="Player1" Artist="A"/><TRACK Name="Player2" Artist="B"/>
<SENTENCE Singer="Solo 1" Part="Beginning">
<NOTE Lyric="First-" MidiNote="60" Duration="2" Bonus="yes"/>
<NOTE Lyric="" MidiNote="0" Duration="2"/>
</SENTENCE>
<SENTENCE Singer="Solo 2">
<NOTE Lyric="Second -" MidiNote="64" Duration="4" FreeStyle="yes"/>
</SENTENCE>
</MELODY>)";
	auto song = library::empty_chart(std::rand());
	setSource(song, fs::temp_directory_path());
	parseChart(song, charts::Format::Xml, xml);
	parseChart(song, charts::Format::Xml, xml);
	auto const& a = song.vocals.tracks.at(song.vocals.find("Player1")).line;
	auto const& b = song.vocals.tracks.at(song.vocals.find("Player2")).line;
	ASSERT_GE(a.notes.size(), 1u);
	ASSERT_EQ(b.notes.size(), 1u);
	EXPECT_EQ(std::string(a.syllable(0)), "First~");
	EXPECT_EQ(a.notes.front().kind, '*');
	EXPECT_EQ(std::string(b.syllable(0)), "Second");
	EXPECT_EQ(b.notes.front().kind, 'F');
	EXPECT_EQ(b.notes.front().begin, 0.5);
	EXPECT_EQ(b.notes.front().end, 1.0);
}

TEST(UnitTest_XmlSongParser, uses_declared_encoding_for_metadata_and_notes) {
	std::string const xml =
		"<?xml version='1.0' encoding='ISO-8859-1'?>"
		"<!--Artist: Caf\xe9--><!--Title: Test-->"
		"<MELODY Tempo='100' Resolution='Semiquaver'>"
		"<SENTENCE><NOTE MidiNote='61' Duration='1' Lyric='ol\xe9'/></SENTENCE></MELODY>";
	auto song = library::empty_chart(std::rand());
	setSource(song, fs::temp_directory_path());
	parseChart(song, charts::Format::Xml, xml);
	EXPECT_EQ(song.info.artist, "Caf\xc3\xa9");
	parseChart(song, charts::Format::Xml, xml);
	auto const& line = song.vocals.tracks.at(song.vocals.find("Player1")).line;
	ASSERT_EQ(line.notes.size(), 1u);
	EXPECT_EQ(std::string(line.syllable(0)), "ol\xc3\xa9 ");
}
