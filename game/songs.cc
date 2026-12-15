#include "songs.hh"
#include "players.hh"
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
 : m_library(browser::open_library(*config.live, chartLocale(), profiles::resources(), UnicodeUtil::codecs(), songlist)) {}

void Songs::reload() {
	m_library->loader->reload_configured(*config.live);
}

struct Songs::SongAccess final : browser::SongAccess {
	explicit SongAccess(Songs& collection) : songs(collection) {}
	Songs& songs;
	UnicodeSearch search;

	settings::Registry const& settings() const noexcept override { return *config.live; }
	void reload() override { songs.reload(); }

	library::Store const& library_store() const noexcept override { return songs.progress().songs(); }

	encoding::Search& matcher() noexcept override { return search; }

	void set_strength(bool caseSensitive) const override {
		UnicodeUtil::m_sortCollator->setStrength(caseSensitive ? icu::Collator::TERTIARY : icu::Collator::SECONDARY);
	}

	highscores::Book const& score_book() const noexcept override { return songs.database().history(); }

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

void Songs::update() {
	SongAccess access(*this);
	m_library->view->update(access);
}

std::unique_ptr<browser::SongAccess> Songs::makeAccess() {
	return std::make_unique<SongAccess>(*this);
}

void Songs::setFilter(rust::Str query) {
	SongAccess access(*this);
	m_library->view->search(access, query);
}

void Songs::typeChange(SortChange diff) {
	SongAccess access(*this);
	m_library->view->filter_kind(access, to_underlying(diff));
}

void Songs::sortSpecificChange(unsigned short sortOrder, bool descending) {
	SongAccess access(*this);
	m_library->view->sort_specific(access, sortOrder, descending);
}
