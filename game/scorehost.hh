#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

namespace encoding { struct Search; }
namespace playlist { struct NowPlaying; }
namespace catalog { struct Text; }
namespace highscores { struct Board; struct Store; }
namespace settings { struct Registry; }

namespace profiles {
	// The live settings registry outlives each profile and score lookup.
	struct Resources {
		virtual ~Resources() = default;
		virtual std::unique_ptr<encoding::Search> matcher() const = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual rust::String points(std::uint32_t score) const = 0;
		virtual rust::String number(std::uint32_t score) const = 0;
		virtual rust::String date(std::int64_t timestamp, rust::Str format) const = 0;
	};
}

namespace vocals { struct Singers; }
namespace profiles {
	struct SongScores;
	struct Profiles;
	struct EntryFrame;

}
