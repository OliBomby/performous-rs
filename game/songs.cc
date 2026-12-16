#include "songs.hh"
#include "configuration.hh"
#include "performous-core/src/scores.rs.h"
#include "unicode.hh"
#include "fs.hh"
#include "performous-core/src/library.rs.h"
#include "rust/cxx.h"
#include "platform.hh"
#include "song.hh"

#include <algorithm>
#include <cstddef>
#include <stdexcept>

Songs::Songs(rust::Slice<std::uint8_t const> songlist)
 : m_library(browser::open_library(chartLocale(), songlist)) {}

namespace {
	struct Locale final : browser::BrowserLocale {
		settings::Registry const& settings() const noexcept override { return *config.live; }
		std::unique_ptr<encoding::Search> matcher() const override { return chartLocale().matcher(); }

		void set_strength(bool caseSensitive) const override {
			UnicodeUtil::m_sortCollator->setStrength(caseSensitive ? icu::Collator::TERTIARY : icu::Collator::SECONDARY);
		}

#if defined(_WIN32) && !defined(__MINGW32__)
		void sort_paths(rust::Slice<library::Live const> rows, rust::Slice<browser::Key> keys) const override {
			// Native drive and separator comparisons, with a single UTF-16
			// conversion per row and no cross-language calls during sorting.
			if (keys.size() < 2) return;
			std::vector<fs::path> paths;
			paths.reserve(rows.size());
			for (auto const& row: rows) paths.push_back(row.song ? songFolder(*row.song) : fs::path{});
			std::stable_sort(keys.data(), keys.data() + keys.size(), [&](auto const& a, auto const& b) {
				auto const& left = rows.at(a.index).song;
				auto const& right = rows.at(b.index).song;
				if (!left || !right) return !left && right;
				return paths[a.index].compare(paths[b.index]) < 0;
			});
		}
#endif
	};
}

browser::SongAccess Songs::access() noexcept {
	static Locale const locale;
	return {progress().songs(), database().history(), locale};
}

void Songs::update() {
	m_library->view->update(access());
}

void Songs::setFilter(rust::Str query) {
	m_library->view->search(access(), query);
}

void Songs::typeChange(SortChange diff) {
	m_library->view->filter_kind(access(), static_cast<int>(diff));
}

void Songs::sortSpecificChange(unsigned short sortOrder, bool descending) {
	m_library->view->sort_specific(access(), sortOrder, descending);
}
