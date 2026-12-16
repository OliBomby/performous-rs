#include "unicode.hh"
#include "assets.hh"
#include "settingshost.hh"
#include "songloader.hh"
#include "performous-core/src/settings.rs.h"
#include "performous-core/src/encoding.rs.h"
#include <gtest/gtest.h>
#include <unicode/ucnv.h>
#include <unicode/errorcode.h>
#include <unicode/stsearch.h>
#include <unicode/tblcoll.h>
#include <thread>
#include <vector>
#include <future>

namespace {
	std::string reference(std::string const& input, char const* page) {
		icu::ErrorCode status;
		std::unique_ptr<UConverter, decltype(&ucnv_close)> decoder(ucnv_open(page, status), &ucnv_close);
		icu::UnicodeString value(input.data(), static_cast<int>(input.size()), decoder.get(), status);
		EXPECT_TRUE(status.isSuccess()) << status.errorName();
		std::string result;
		value.toUTF8String(result);
		return result;
	}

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
		auto input = assets::bytes(bytes);
		EXPECT_EQ(encoding::transcode(host, input, page), reference(bytes, page)) << page;
	}
}

TEST(SongText, LegacyAndMalformedChartsMatchIcuStrings) {
	for (auto page: {"Shift_JIS", "GB18030", "ISO-2022-JP", "UTF-8", "UTF-16LE", "UTF-16BE", "UTF-7"}) {
		for (std::string const& raw: std::vector<std::string>{
				"\x1b$B$\x22$\x24", "abc", "\x82\xa0\x82", "+ZeVnLIqe-", std::string("a\0\xff\xfe", 4),
				"\xf0\x90\x80", "\xed\xa0\x80", "\x80\xff", ""}) {
			EXPECT_EQ(encoding::transcode(UnicodeUtil::codecs(), assets::bytes(raw), page), reference(raw, page)) << page;
		}
	}
}

TEST(SongText, CaseExpansionAndInvalidUtf8) {
	std::string input = "\xef\xbb\xbf";
	std::string expected;
	for (int i = 0; i < 80; ++i) {
		input += "ﬃ";
		expected += "FFI";
	}
	input += "\xf0\x90\x80";
	EXPECT_EQ(mapped(input, encoding::Mapping::Upper), expected + "\xef\xbf\xbd");
	EXPECT_TRUE(encoding::case_equal(UnicodeUtil::codecs(), assets::bytes("a\xed\xa0\x80"), assets::bytes("A���"), true));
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
	UErrorCode status = U_ZERO_ERROR;
	UnicodeUtil::Collator english(ucol_open("en", &status), &ucol_close);
	ASSERT_TRUE(english && U_SUCCESS(status));
	ucol_setStrength(english.get(), UCOL_PRIMARY);
	UnicodeSearch search(english.get());
	std::vector<std::string> rows = {"one", "Caf\xc3\xa9", "CAFETERIA", "Cafe\xcc\x81", "До свидания",
		"東京", "x", std::string("a\0b", 3), "file\xff", "b", "second\nCafe\nalbum", "CAF\xc3\x89", "tail"};
	for (auto query: {"cafe", "a", "東", "до", "b", "album", "absent"}) {
		search.set_term(encoding::wide(assets::bytes(query)));
		auto pattern = icu::UnicodeString::fromUTF8(query);
		error.reset();
		for (auto const& row: rows) {
			auto candidate = icu::UnicodeString::fromUTF8(row);
			icu::StringSearch fresh(pattern, candidate, rules, nullptr, error);
			auto expected = fresh.first(error) != USEARCH_DONE;
			EXPECT_EQ(search.matches(encoding::wide(assets::bytes(row))), expected) << query << " in " << row;
		}
	}
}

TEST(SongText, LocaleChangesPreserveCaseAndArtistKeys) {
	auto catalog = i18n::catalog();
	auto original = settings::current_language();
	std::string title = "i I ı İ ß ĳssel ijssel αΣ ﬃ 東京 🎤";
	auto text = icu::UnicodeString::fromUTF8(title);
	auto wide = encoding::wide(assets::bytes(title));
	for (auto id: {"de_DE.UTF-8", "tr_TR.UTF-8", "az_AZ", "nl_NL", "lt_LT", "ja_JP", "zh_CN", "en_US.UTF-8"}) {
		SCOPED_TRACE(id);
		settings::set_language(*catalog, id, false);
		auto locale = icu::Locale::createCanonical(id);
		std::string expected;
		icu::UnicodeString(text).toUpper(locale).toUTF8String(expected);
		EXPECT_EQ(mapped("\xef\xbb\xbf" + title, encoding::Mapping::Upper), expected);
		expected.clear();
		icu::UnicodeString(text).toTitle(nullptr, locale, 0).toUTF8String(expected);
		EXPECT_EQ(mapped("\xef\xbb\xbf" + title, encoding::Mapping::Title), expected);

		icu::ErrorCode status;
		locale.setUnicodeKeywordValue("co", "standard", status);
		std::unique_ptr<icu::Collator> reference(icu::Collator::createInstance(locale, status));
		ASSERT_TRUE(reference && status.isSuccess());
		for (bool sensitive: {true, false}) {
			chartLocale().set_strength(sensitive);
			auto snapshot = library::copy_collator();
			chartLocale().set_strength(!sensitive);
			reference->setStrength(sensitive ? icu::Collator::TERTIARY : icu::Collator::SECONDARY);
			std::vector<std::uint8_t> key(reference->getSortKey(text, nullptr, 0));
			reference->getSortKey(text, key.data(), static_cast<std::int32_t>(key.size()));
			std::vector<std::uint8_t> result(key.size());
			EXPECT_EQ(snapshot->artist_key({wide.data(), wide.size()}, {result.data(), result.size()}), static_cast<std::int32_t>(key.size()));
			EXPECT_EQ(result, key);
		}
	}
	settings::set_language(*catalog, original, true);
}
