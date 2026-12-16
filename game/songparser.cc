#include "song.hh"

#include "assets.hh"
#include "configuration.hh"
#include "unicode.hh"
#include "performous-core/src/encoding.rs.h"
#include "performous-core/src/catalog.rs.h"

#if defined(_WIN32) && !defined(__MINGW32__)
#include "performous-core/src/browser.rs.h"
#include <algorithm>
#endif

#include <locale>
#include <limits>

namespace {
	struct ArtistKeys final: library::ArtistCollator {
		explicit ArtistKeys(icu::Collator const& source): collator(source.clone()) {
			if (!collator) throw std::runtime_error("unicode/error: Cannot copy song list collator");
		}
		std::unique_ptr<icu::Collator> collator;
		std::int32_t artist_key(rust::Str text, rust::Slice<std::uint8_t> bytes) const override {
			if (text.size() > std::numeric_limits<std::int32_t>::max() ||
			    bytes.size() > std::numeric_limits<std::int32_t>::max())
				throw std::runtime_error("unicode/error: Sorting comparison error in CmpByField<std::string> ");
			auto artist = icu::UnicodeString::fromUTF8({text.data(), static_cast<std::int32_t>(text.size())});
			return collator->getSortKey(artist, bytes.data(), static_cast<std::int32_t>(bytes.size()));
		}
	};

	struct ChartLocale final: library::ChartText {
		void set_strength(bool caseSensitive) const override {
			UnicodeUtil::m_sortCollator->setStrength(caseSensitive ? icu::Collator::TERTIARY : icu::Collator::SECONDARY);
		}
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
			result.sizes = encoding::owned_bytes(sizes);
			return result;
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		settings::Registry const& settings() const noexcept override { return config.get(); }
#endif

		rust::String together() const override { return _("Together"); }
		rust::String language() const override { return i18n::locale()->getLanguage(); }
	};
}

std::unique_ptr<library::ArtistCollator> library::copy_collator() {
	auto const& source = UnicodeUtil::m_sortCollator;
	if (!source) throw std::runtime_error("unicode/error: Cannot copy song list collator");
	return std::make_unique<ArtistKeys>(*source);
}

#if defined(_WIN32) && !defined(__MINGW32__)
void browser::sort_paths(rust::Slice<browser::Key> keys) {
	// Native drive and separator comparisons, with a single UTF-16
	// conversion per row and no cross-language calls during sorting.
	if (keys.size() < 2) return;
	std::vector<fs::path> paths(keys.size());
	for (auto const& key: keys) paths.at(key.index) = assets::path(key.text);
	std::stable_sort(keys.data(), keys.data() + keys.size(), [&](auto const& a, auto const& b) {
		if (!a.number || !b.number) return a.number < b.number;
		return paths[a.index].compare(paths[b.index]) < 0;
	});
}
#endif

library::ChartText const& chartLocale() noexcept {
	static ChartLocale const instance;
	return instance;
}
