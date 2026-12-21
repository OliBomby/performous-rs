#include "icu.hh"
#include "settingshost.hh"
#include "unicode.hh"

namespace {
	UnicodeUtil::Collator collator(rust::Str locale, UCollationStrength strength) {
		UErrorCode error = U_ZERO_ERROR;
		UnicodeUtil::Collator result(ucol_open(std::string(locale).c_str(), &error), &ucol_close);
		if (!result || U_FAILURE(error))
			throw std::runtime_error("Unable to create search collator. error: " + encoding::diagnostic(error));
		ucol_setStrength(result.get(), strength);
		return result;
	}

	struct Catalog final: settings::LocaleHost {
		void publish_collators(rust::Str search, rust::Str sort) override {
			auto primary = collator(search, UCOL_PRIMARY);
			auto secondary = collator(sort, UCOL_SECONDARY);
			UnicodeUtil::m_searchCollator = std::move(primary);
			UnicodeUtil::m_sortCollator = std::move(secondary);
		}
	};
}

std::unique_ptr<settings::LocaleHost> i18n::catalog() {
	return std::make_unique<Catalog>();
}
