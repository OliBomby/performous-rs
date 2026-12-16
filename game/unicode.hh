#pragma once

#include "encodinghost.hh"
#include <memory>
#include <optional>
#include <unicode/stsearch.h>
#include <string>
#include <string_view>
#include <utility>
#include <unicode/errorcode.h>
#include <unicode/tblcoll.h>

class UnicodeUtil {
	public:
	UnicodeUtil() = delete;
	~UnicodeUtil() = delete;
	static encoding::Codecs const& codecs() noexcept;
	static std::string convertToUTF8(std::string_view text, std::string_view filename = {});
	static std::string toLower (std::string_view str);

	static std::unique_ptr<icu::RuleBasedCollator> m_searchCollator;
	static std::unique_ptr<icu::RuleBasedCollator> m_sortCollator;
};

class UnicodeSearch final: public encoding::Search {
	icu::UnicodeString term;
	icu::ErrorCode error;
	icu::RuleBasedCollator* locale;
	std::optional<icu::StringSearch> search;
public:
	explicit UnicodeSearch(icu::RuleBasedCollator* collator = UnicodeUtil::m_searchCollator.get()): locale(collator) {}
	encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
	void set_term(rust::Str text) override;
	bool matches(encoding::Bytes bytes) override;
};
