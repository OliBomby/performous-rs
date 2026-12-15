#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <stdexcept>

#include "song_fwd.hh"

namespace library {
	struct Chart;
	struct Live;
	struct Store;
}

namespace settings { struct Registry; struct Item; }
namespace encoding { struct Search; }
namespace highscores { struct Book; }
namespace browser {
	struct Key;
	// One browser operation on the calling thread, under the browser lock.
	// References into a song are valid for the lifetime of that live row.
	struct SongAccess {
		// The browser lock pins the selected song while its notes load.
		library::Chart& preview_chart(std::shared_ptr<Song>& song) {
			if (!song) throw std::logic_error("No active song preview");
			return *song;
		}
		virtual ~SongAccess() = default;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual void reload() = 0;
		virtual library::Store const& library_store() const noexcept = 0;
		virtual encoding::Search& matcher() noexcept = 0;
		virtual void set_strength(bool caseSensitive) const = 0;
		virtual highscores::Book const& score_book() const noexcept = 0;
#if defined(_WIN32) && !defined(__MINGW32__)
		virtual void sort_paths(rust::Slice<library::Live const>, rust::Slice<Key>) const = 0;
#endif
	};
}
