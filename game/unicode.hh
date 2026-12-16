#pragma once

#include "encodinghost.hh"

struct UCollator;
struct UStringSearch;

class UnicodeUtil {
public:
	UnicodeUtil() = delete;
	using Collator = std::unique_ptr<UCollator, void(*)(UCollator*)>;
	static encoding::Codecs const& codecs() noexcept;
	static Collator m_searchCollator;
	static Collator m_sortCollator;
};

class UnicodeSearch final: public encoding::Search {
	// ICU borrows both ranges until replacement or close.
	encoding::Wide term, candidate;
	UCollator const* locale;
	std::unique_ptr<UStringSearch, void(*)(UStringSearch*)> search;
	bool failed = false;
public:
	explicit UnicodeSearch(UCollator const* collator = UnicodeUtil::m_searchCollator.get());
	encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
	void set_term(encoding::Wide text) override;
	bool matches(encoding::Wide text) override;
};
