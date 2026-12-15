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
	struct PickerFrame;
	struct PickerHost {
		virtual ~PickerHost() = default;
		virtual PickerFrame browse() = 0;
	};

	// One browser operation on the calling thread, under the browser lock.
	// References into a song are valid for the lifetime of that live row.
	struct SongAccess {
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

namespace notegraph { struct Painter; }
namespace playlist { struct Queue; struct NowPlaying; }
namespace browser {
	// A browser interaction never retains an input, title or path. The
	// current preview stays pinned until its replacement has loaded notes.
	struct Controls {
		virtual ~Controls() = default;
		virtual playlist::Queue const& queue() const noexcept = 0;
		virtual void notice(rust::Str) = 0;
		virtual bool has_stage() const = 0;
		virtual playlist::NowPlaying& playing() noexcept = 0;
		virtual void activate(rust::Str) = 0;
		virtual void save_config(bool system) = 0;
		virtual void logo(bool) = 0;
		library::Chart& preview_chart(std::shared_ptr<Song>& song) {
			if (!song) throw std::logic_error("No active song preview");
			return *song;
		}
		virtual void load_notes(std::shared_ptr<Song> const&) = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual notegraph::Painter const& painter() const = 0;
	};
}
