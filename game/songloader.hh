#pragma once

#include "rust/cxx.h"
#include "song_fwd.hh"
#include <memory>
#include <stdexcept>
#include <cstdint>

namespace library {
	struct ChartText;
	struct Chart;

	struct ArtistCollator {
		virtual ~ArtistCollator() = default;
		virtual std::int32_t artist_key(rust::Str, rust::Slice<std::uint8_t>) const = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<ArtistCollator> copy_collator() { throw std::runtime_error("Missing ICU collator"); }
#else
	std::unique_ptr<ArtistCollator> copy_collator();
#endif
}

#ifdef PERFORMOUS_CORE_ONLY
inline library::ChartText const& chartLocale() { throw std::runtime_error("Missing song loader adapter"); }
#else
library::ChartText const& chartLocale() noexcept;
#endif

namespace encoding { struct Codecs; struct Search; }
namespace settings { struct Registry; }

namespace catalog {
	struct Calendar;
	struct Grouping;
	struct Text {
		virtual ~Text() = default;
		virtual encoding::Codecs const& codecs() const noexcept = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual settings::Registry const& settings() const noexcept = 0;
#endif
		virtual std::unique_ptr<encoding::Search> matcher() const = 0;
		virtual Grouping grouping() const = 0;
		virtual Calendar calendar(std::int64_t timestamp, bool utc, rust::Str pattern) const = 0;
	};
}

namespace library {
	struct ChartText: catalog::Text {
		catalog::Text const& locale() const noexcept { return *this; }
		virtual void set_strength(bool caseSensitive) const = 0;
		virtual rust::String together() const = 0;
		virtual rust::String language() const = 0;
	};
}
