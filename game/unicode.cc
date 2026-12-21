#include "icu.hh"
#include "unicode.hh"
#include "application.hh"
#include "performous-core/src/encoding.rs.h"
#include <unicode/usearch.h>
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include <unicode/ubidi.h>
#endif

UnicodeUtil::Collator UnicodeUtil::m_searchCollator(nullptr, &ucol_close);
UnicodeUtil::Collator UnicodeUtil::m_sortCollator(nullptr, &ucol_close);

namespace {
	using namespace encoding;

	struct Icu final: Codecs {
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		Paragraph paragraph(Text text) const override {
			UErrorCode error = U_ZERO_ERROR;
			std::unique_ptr<UBiDi, decltype(&ubidi_close)> bidi(ubidi_open(), &ubidi_close);
			ubidi_setPara(bidi.get(), text.data(), length(text.size()), UBIDI_DEFAULT_LTR, nullptr, &error);
			static_assert(UBIDI_LTR == 0);
			if (U_FAILURE(error)) return {0, static_cast<std::int32_t>(error), u_errorName(error)};
			return {static_cast<std::int32_t>(ubidi_getDirection(bidi.get())), 0, {}};
		}
#endif
	};
}

encoding::Codecs const& cli::desktop_codecs() noexcept { return UnicodeUtil::codecs(); }

encoding::Codecs const& UnicodeUtil::codecs() noexcept {
	static Icu const icu;
	return icu;
}

UnicodeSearch::UnicodeSearch(UCollator const* collator): locale(collator), search(nullptr, &usearch_close) {}

void UnicodeSearch::set_term(encoding::Wide text) {
	search.reset();
	failed = false;
	term = std::move(text);
}

bool UnicodeSearch::matches(encoding::Wide text) {
	if (failed) return false;
	UErrorCode error = U_ZERO_ERROR;
	auto n = encoding::length(text.size());
	if (search) usearch_setText(search.get(), text.data(), n, &error);
	else search.reset(usearch_openFromCollator(term.data(), encoding::length(term.size()), text.data(), n, locale, nullptr, &error));
	if (!search || U_FAILURE(error)) {
		search.reset();
		failed = true;
		return false;
	}
	candidate = std::move(text);
	auto index = usearch_first(search.get(), &error);
	failed = U_FAILURE(error);
	return index != USEARCH_DONE;
}
