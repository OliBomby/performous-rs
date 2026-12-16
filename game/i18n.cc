#include "i18n.hh"

#include "config.hh"
#include "configuration.hh"
#include "unicode.hh"

#include <boost/locale/generator.hpp>
#include <boost/locale/util.hpp>
#include <stdexcept>

namespace {
	std::shared_ptr<icu::Locale const> active = std::make_shared<icu::Locale>(icu::Locale::getEnglish());
	boost::locale::generator generator;

	void check(icu::ErrorCode& error, std::string const& operation) {
		if (error.isFailure())
			throw std::runtime_error("Error " + std::to_string(error.get()) + " creating " + operation + " locale: " + error.errorName());
	}

	std::unique_ptr<icu::RuleBasedCollator> collator(icu::Locale const& locale) {
		icu::ErrorCode error;
		std::unique_ptr<icu::Collator> base(icu::Collator::createInstance(locale, error));
		auto* rules = dynamic_cast<icu::RuleBasedCollator*>(base.get());
		if (!rules || error.isFailure())
			throw std::runtime_error("Unable to create search collator. error: " + std::to_string(error.get()) + ": " + error.errorName());
		base.release();
		return std::unique_ptr<icu::RuleBasedCollator>(rules);
	}

	struct Catalog final: settings::LocaleHost {
		icu::Locale requested;
		icu::Locale search;
		icu::Locale sort;

		void add_path(rust::Slice<std::uint8_t const> path) override { generator.add_messages_path(nativeText(path)); }
		void start_catalog() override {
			generator.add_messages_domain(PACKAGE);
			generator.locale_cache_enabled(true);
		}
		void preload(rust::Str key) override { generator(std::string(key)); }
		rust::String system_locale() const override { return boost::locale::util::get_system_locale(true); }

		void select_locale(rust::Str key) override {
			requested = icu::Locale::createCanonical(std::string(key).c_str());
			search = requested;
			sort = requested;
		}
		void standard_order() override {
			icu::ErrorCode error;
#if U_ICU_VERSION_MAJOR_NUM >= 63
			sort.setUnicodeKeywordValue("co", "standard", error);
#else
			sort.setKeywordValue("collation", "standard", error);
#endif
			check(error, "sorting");
		}
		void search_order() override {
			icu::ErrorCode error;
#if U_ICU_VERSION_MAJOR_NUM >= 63
			search.setUnicodeKeywordValue("co", "search", error);
#else
			// Older Performous builds assigned both keywords to sort.
			sort.setKeywordValue("collation", "search", error);
#endif
			check(error, "search");
		}
		void install_messages(rust::Str key) override { std::locale::global(generator(std::string(key))); }
		void publish_collators() override {
			auto primary = collator(search);
			auto secondary = collator(sort);
			primary->setStrength(icu::Collator::PRIMARY);
			secondary->setStrength(icu::Collator::SECONDARY);
			UnicodeUtil::m_searchCollator = std::move(primary);
			UnicodeUtil::m_sortCollator = std::move(secondary);
			// A chart may still be converting text with the previous locale.
			std::atomic_store(&active, std::make_shared<icu::Locale const>(requested));
		}
	};
}

std::unique_ptr<settings::LocaleHost> i18n::catalog() {
	return std::make_unique<Catalog>();
}

std::shared_ptr<icu::Locale const> i18n::locale() {
	return std::atomic_load(&active);
}
