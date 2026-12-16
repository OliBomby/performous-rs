#include "icu.hh"
#include "settingshost.hh"
#include "unicode.hh"
#include <unicode/uloc.h>

#ifdef _WIN32
#include <windows.h>
rust::String i18n::user_locale() {
	char language[16]{}, country[16]{};
	if (!GetLocaleInfoA(LOCALE_USER_DEFAULT, LOCALE_SISO639LANGNAME, language, sizeof language) ||
		!GetLocaleInfoA(LOCALE_USER_DEFAULT, LOCALE_SISO3166CTRYNAME, country, sizeof country)) return "C";
	return std::string(language) + "_" + country + ".UTF-8";
}
#endif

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
		rust::String select_locale(rust::Str key) override {
			std::string name(key);
			std::string buffer(name.size() + ULOC_FULLNAME_CAPACITY, 0);
			UErrorCode error = U_ZERO_ERROR;
			auto size = uloc_canonicalize(name.c_str(), buffer.data(), encoding::length(buffer.size()), &error);
			if (error == U_BUFFER_OVERFLOW_ERROR) {
				buffer.resize(static_cast<std::size_t>(size) + 1);
				error = U_ZERO_ERROR;
				size = uloc_canonicalize(name.c_str(), buffer.data(), encoding::length(buffer.size()), &error);
			}
			if (U_FAILURE(error)) throw std::runtime_error("unicode/error: " + encoding::diagnostic(error));
			return {buffer.data(), static_cast<std::size_t>(size)};
		}

		rust::String order(rust::Str locale, rust::Str keyword) override {
			std::string buffer(locale);
			buffer.resize(buffer.size() + sizeof("@collation=") + keyword.size());
			UErrorCode error = U_ZERO_ERROR;
			auto size = uloc_setKeywordValue("collation", std::string(keyword).c_str(), buffer.data(), encoding::length(buffer.size()), &error);
			if (U_FAILURE(error)) {
				std::string operation = keyword == "standard" ? "sorting" : "search";
				throw std::runtime_error("Error " + std::to_string(error) + " creating " + operation + " locale: " + u_errorName(error));
			}
			return {buffer.data(), static_cast<std::size_t>(size)};
		}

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
