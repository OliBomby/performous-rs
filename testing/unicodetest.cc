#include "unicode.hh"
#include "assets.hh"
#include "performous-core/src/encoding.rs.h"
#include <gtest/gtest.h>
#include <thread>
#include <vector>
#include <future>

namespace {
	std::string converted(std::string const& input) {
		auto bytes = encoding::converted_bytes(UnicodeUtil::codecs(), assets::bytes(input));
		return {bytes.begin(), bytes.end()};
	}

	std::string mapped(std::string const& input, encoding::Mapping mode) {
		return std::string(encoding::map_case(UnicodeUtil::codecs(), assets::bytes(input), mode));
	}
}

TEST(SongText, BomAndEmbeddedNul) {
	std::string bom = "\xef\xbb\xbf";
	std::string name("a\0b", 3);
	EXPECT_EQ(converted(bom + name), name);
	EXPECT_EQ(converted(bom + bom + name), bom + name);
	EXPECT_EQ(mapped(bom + bom + name, encoding::Mapping::Upper), std::string("A\0B", 3));
	EXPECT_EQ(converted(bom + "\xff"), "\xff");
	EXPECT_TRUE(encoding::case_equal(UnicodeUtil::codecs(), assets::bytes(bom + name), assets::bytes(std::string("A\0B", 3)), true));
	EXPECT_FALSE(encoding::case_equal(UnicodeUtil::codecs(), assets::bytes(bom + name), assets::bytes("a"), true));
}

TEST(SongText, IcuCaseAndDirection) {
	std::string bom = "\xef\xbb\xbf";
	std::string street = "Stra\xc3\x9f" "e";
	EXPECT_TRUE(encoding::case_equal(UnicodeUtil::codecs(), assets::bytes(bom + street), assets::bytes("STRASSE"), false));
	EXPECT_EQ(mapped(bom + street, encoding::Mapping::Upper), "STRASSE");
	EXPECT_EQ(mapped(bom + "red BLUE", encoding::Mapping::Title), "Red Blue");
	EXPECT_EQ(mapped(bom + "ABC", encoding::Mapping::Lower), "abc");
	EXPECT_FALSE(encoding::right_to_left(UnicodeUtil::codecs(), assets::bytes(bom + "abc")));
	EXPECT_TRUE(encoding::right_to_left(UnicodeUtil::codecs(), assets::bytes(bom + "\xd7\x90\xd7\x91")));
	EXPECT_TRUE(encoding::right_to_left(UnicodeUtil::codecs(), assets::bytes(bom + "a \xd7\x90")));
}

TEST(SongText, ComparesTwoLegacyTitlesOnTheSameThread) {
	std::string lower("\xff\xfe" "a\0b\0c\0", 8);
	std::string upper("\xff\xfe" "A\0B\0C\0", 8);
	auto& host = UnicodeUtil::codecs();
	EXPECT_TRUE(encoding::case_equal(host, assets::bytes(lower), assets::bytes(upper), false));
	upper[6] = 'D';
	EXPECT_FALSE(encoding::case_equal(host, assets::bytes(lower), assets::bytes(upper), false));
}

TEST(SongText, ConcurrentLegacyConversion) {
	auto decode = [] {
		std::string raw("\xff\xfe" "a\0b\0c\0", 8);
		for (int i = 0; i != 100; ++i)
			if (converted(raw) != "abc") return false;
		return true;
	};
	auto other = std::async(std::launch::async, decode);
	EXPECT_TRUE(decode());
	EXPECT_TRUE(other.get());
}

TEST(SongText, SingleByteChartsMatchEveryIcuCodePoint) {
	auto& host = UnicodeUtil::codecs();
	std::string bytes;
	for (unsigned i = 0; i < 256; ++i) bytes.push_back(static_cast<char>(i));
	for (auto page: {"windows-1250", "cp1250", "windows-1251", "cp1251", "windows-1252", "cp1252",
					 "windows-1254", "cp1254", "ISO-8859-1", "ISO-8859-2", "ISO-8859-5", "ISO-8859-9", "ISO-8859-15"}) {
		auto decoder = host.open(page);
		ASSERT_TRUE(decoder);
		auto input = assets::bytes(bytes);
		EXPECT_EQ(encoding::transcode(host, input, page), host.decode(input, *decoder)) << page;
	}
}

TEST(SongText, DeclaredEncodingsSurviveInterleavedAndFailedOpens) {
	auto decode = [] {
		std::string wide("a\0b\0c\0", 6);
		for (int i = 0; i != 30; ++i) {
			if (std::string(encoding::transcode(UnicodeUtil::codecs(), assets::bytes("\x80"), "windows-1252")) != "\xe2\x82\xac") return false;
			if (std::string(encoding::transcode(UnicodeUtil::codecs(), assets::bytes(wide), "UTF-16LE")) != "abc") return false;
		}
		return true;
	};
	auto other = std::async(std::launch::async, decode);
	EXPECT_THROW(encoding::transcode(UnicodeUtil::codecs(), assets::bytes("abc"), "unknown-performous-encoding"), rust::Error);
	EXPECT_TRUE(decode());
	EXPECT_TRUE(other.get());
}

TEST(SongText, AQueryMatchesTheFreshIcuIteratorAcrossRows) {
	icu::ErrorCode error;
	std::unique_ptr<icu::Collator> collator(icu::Collator::createInstance(icu::Locale::getEnglish(), error));
	ASSERT_TRUE(error.isSuccess());
	auto rules = dynamic_cast<icu::RuleBasedCollator*>(collator.get());
	ASSERT_NE(rules, nullptr);
	rules->setStrength(icu::Collator::PRIMARY);
	UnicodeSearch search(rules);
	std::vector<std::string> rows = {"one", "Caf\xc3\xa9", "CAFETERIA", "Cafe\xcc\x81", "До свидания",
		"東京", "x", std::string("a\0b", 3), "file\xff", "b", "second\nCafe\nalbum", "CAF\xc3\x89", "tail"};
	for (auto query: {"cafe", "a", "東", "до", "b", "album", "absent"}) {
		search.set_term(query);
		auto pattern = icu::UnicodeString::fromUTF8(query);
		error.reset();
		for (auto const& row: rows) {
			auto candidate = icu::UnicodeString::fromUTF8(row);
			icu::StringSearch fresh(pattern, candidate, rules, nullptr, error);
			auto expected = fresh.first(error) != USEARCH_DONE;
			EXPECT_EQ(search.matches(assets::bytes(row)), expected) << query << " in " << row;
		}
	}
}
