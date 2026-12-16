#include "icu.hh"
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

#include <limits>

namespace {
	struct ArtistKeys final: library::ArtistCollator {
		explicit ArtistKeys(UCollator const* source): collator(nullptr, &ucol_close) {
			UErrorCode error = U_ZERO_ERROR;
#if U_ICU_VERSION_MAJOR_NUM >= 71
			collator.reset(ucol_clone(source, &error));
#else
			collator.reset(ucol_safeClone(source, nullptr, nullptr, &error));
#endif
			if (U_FAILURE(error) || !collator) throw std::runtime_error("unicode/error: Cannot copy song list collator");
		}
		UnicodeUtil::Collator collator;
		std::int32_t artist_key(encoding::Text text, rust::Slice<std::uint8_t> bytes) const override {
			if (text.size() > std::numeric_limits<std::int32_t>::max() ||
			    bytes.size() > std::numeric_limits<std::int32_t>::max())
				throw std::runtime_error("unicode/error: Sorting comparison error in CmpByField<std::string> ");
			return ucol_getSortKey(collator.get(), text.data(), encoding::length(text.size()), bytes.data(), encoding::length(bytes.size()));
		}
	};

	struct ChartLocale final: library::ChartText {
		void set_strength(bool caseSensitive) const override {
			ucol_setStrength(UnicodeUtil::m_sortCollator.get(), caseSensitive ? UCOL_TERTIARY : UCOL_SECONDARY);
		}
		std::unique_ptr<encoding::Search> matcher() const override {
			return std::make_unique<UnicodeSearch>();
		}
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		settings::Registry const& settings() const noexcept override { return config.get(); }
#endif
	};
}

std::unique_ptr<library::ArtistCollator> library::copy_collator() {
	auto const& source = UnicodeUtil::m_sortCollator;
	if (!source) throw std::runtime_error("unicode/error: Cannot copy song list collator");
	return std::make_unique<ArtistKeys>(source.get());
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
