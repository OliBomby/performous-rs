#include "icu.hh"
#include "unicode.hh"
#include "application.hh"
#include "performous-core/src/encoding.rs.h"
#include <unicode/ucnv.h>
#include <unicode/usearch.h>
#include <unicode/ustring.h>
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include <unicode/ubidi.h>
#endif

UnicodeUtil::Collator UnicodeUtil::m_searchCollator(nullptr, &ucol_close);
UnicodeUtil::Collator UnicodeUtil::m_sortCollator(nullptr, &ucol_close);

encoding::Converter::Converter(rust::Str name): handle(nullptr, &ucnv_close) {
	UErrorCode error = U_ZERO_ERROR;
	handle.reset(ucnv_open(std::string(name).c_str(), &error));
	if (U_FAILURE(error)) throw std::runtime_error("unicode/error: " + diagnostic(error));
}

namespace {
	using namespace encoding;

	struct Icu final: Codecs {
		Decoder open(rust::Str name) const override { return std::make_unique<Converter>(name); }
		std::size_t convert(Bytes bytes, Converter const& decoder, Output out) const override {
			UErrorCode error = U_ZERO_ERROR;
			auto text = reinterpret_cast<char const*>(bytes.data());
			auto size = ucnv_toUChars(decoder.handle.get(), out.data(), length(out.size()), text, length(bytes.size()), &error);
			if (error != U_BUFFER_OVERFLOW_ERROR && U_FAILURE(error))
				throw std::runtime_error("Couldn't convert string: " + std::string(text, bytes.size()) + " to UTF-8. Error: " + diagnostic(error));
			return static_cast<std::size_t>(size);
		}

		std::size_t map(Text in, Output out, Mapping mapping, rust::Str locale) const override {
			std::string id(locale);
			UErrorCode error = U_ZERO_ERROR;
			auto n = length(in.size()), capacity = length(out.size());
			std::int32_t size;
			switch (mapping) {
				case Mapping::Lower: size = u_strToLower(out.data(), capacity, in.data(), n, id.c_str(), &error); break;
				case Mapping::Upper: size = u_strToUpper(out.data(), capacity, in.data(), n, id.c_str(), &error); break;
				case Mapping::Title: size = u_strToTitle(out.data(), capacity, in.data(), n, nullptr, id.c_str(), &error); break;
				default: throw std::logic_error("Invalid case mapping");
			}
			if (error != U_BUFFER_OVERFLOW_ERROR && U_FAILURE(error))
				throw std::runtime_error("unicode/error: " + diagnostic(error));
			return static_cast<std::size_t>(size);
		}

		bool folded_equal(Text left, Text right) const override {
			UErrorCode error = U_ZERO_ERROR;
			auto diff = u_strCaseCompare(left.data(), length(left.size()), right.data(), length(right.size()), U_FOLD_CASE_DEFAULT, &error);
			if (U_FAILURE(error)) throw std::runtime_error("unicode/error: " + diagnostic(error));
			return diff == 0;
		}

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
