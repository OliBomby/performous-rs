#include "song.hh"

#include "assets.hh"
#include "configuration.hh"
#include "unicode.hh"
#include "performous-core/src/catalog.rs.h"

#include <chrono>
#include <ctime>
#include <locale>
#include <fmt/chrono.h>

namespace {
	struct ChartLocale final: library::ChartText {
		std::unique_ptr<encoding::Search> matcher() const override {
			return std::make_unique<UnicodeSearch>();
		}
		catalog::Grouping grouping() const override {
			std::locale current;
			auto const& numbers = std::use_facet<std::numpunct<char>>(current);
			auto sizes = numbers.grouping();
			char separator = numbers.thousands_sep();
			catalog::Grouping result{};
			if (sizes.empty() || !separator) return result;
			result.separator = rust::String(&separator, 1);
			for (unsigned char size : sizes) result.sizes.push_back(size);
			return result;
		}
		catalog::Calendar calendar(std::int64_t timestamp, bool utc, rust::Str pattern) const override {
			auto point = std::chrono::system_clock::time_point(std::chrono::seconds(timestamp));
			std::tm fields{};
			if (utc) fields = fmt::gmtime(point);
			else {
				auto value = std::chrono::system_clock::to_time_t(point);
#ifdef _WIN32
				if (localtime_s(&fields, &value) != 0) return {};
#else
				if (!localtime_r(&value, &fields)) return {};
#endif
			}
			rust::String localized;
			if (!pattern.empty()) {
				auto spec = fmt::format("{{:{}}}", std::string(pattern));
				localized = fmt::format(fmt::runtime(spec), fields);
			}
			return {true, fields.tm_year + 1900, fields.tm_mon + 1, fields.tm_mday,
			        fields.tm_hour, fields.tm_min, fields.tm_sec, std::move(localized)};
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		settings::Registry const& settings() const noexcept override { return *config.live; }

		rust::String together() const override { return _("Together"); }
		rust::String language() const override { return i18n::locale()->getLanguage(); }
	};
}

fs::path songFolder(Song const& song) {
	return assets::path({song.folder.data(), song.folder.size()});
}

library::ChartText const& chartLocale() noexcept {
	static ChartLocale const instance;
	return instance;
}
