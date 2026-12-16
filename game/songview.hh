#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <stdexcept>

#include "song_fwd.hh"

namespace library {
	struct Chart;
	struct Live;
}

namespace settings { struct Registry; struct Item; }
namespace encoding { struct Search; }
namespace browser {
	struct Key;
	struct SongAccess;
	// The browser lock pins the selected song while its notes load.
	inline library::Chart& preview_chart(SongAccess const&, std::shared_ptr<Song>& song) {
		if (!song) throw std::logic_error("No active song preview");
		return *song;
	}
	struct BrowserLocale {
		virtual ~BrowserLocale() = default;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual std::unique_ptr<encoding::Search> matcher() const = 0;
		virtual void set_strength(bool caseSensitive) const = 0;
#if defined(_WIN32) && !defined(__MINGW32__)
		virtual void sort_paths(rust::Slice<library::Live const>, rust::Slice<Key>) const = 0;
#endif
	};
}
