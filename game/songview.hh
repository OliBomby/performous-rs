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

namespace browser {
	struct Key;
	struct SongAccess;
	// The browser lock pins the selected song while its notes load.
	inline library::Chart& preview_chart(SongAccess const&, std::shared_ptr<Song>& song) {
		if (!song) throw std::logic_error("No active song preview");
		return *song;
	}
#if defined(_WIN32) && !defined(__MINGW32__)
#ifdef PERFORMOUS_CORE_ONLY
	inline void sort_paths(rust::Slice<library::Live const>, rust::Slice<Key>) {
		throw std::runtime_error("Missing native path comparator");
	}
#else
	void sort_paths(rust::Slice<library::Live const>, rust::Slice<Key>);
#endif
#endif
}
