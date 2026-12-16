#pragma once

#include "rust/cxx.h"
#include "song_fwd.hh"
#include <memory>
#include <cstdint>

namespace library {
	struct ChartText;
	struct Chart;

	// The loading thread owns the visitor for the full scan. The desktop
	// captures metadata while holding the browser lock for a repeated song.
	struct Visitor {
		virtual ~Visitor() = default;
		virtual ChartText const& chart_text() const noexcept = 0;
		virtual void copy_collator() = 0;
		virtual std::int32_t artist_key(rust::Str, rust::Slice<std::uint8_t>) const = 0;
	};
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<Visitor> make_visitor() { return {}; }
#else
	std::unique_ptr<Visitor> make_visitor();
#endif
}

namespace encoding { struct Codecs; struct Search; }
namespace settings { struct Registry; }

namespace catalog {
	struct Calendar;
	struct Text {
		virtual ~Text() = default;
		virtual encoding::Codecs const& codecs() const noexcept = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual std::unique_ptr<encoding::Search> matcher() const = 0;
		virtual rust::String number(std::uint32_t value, std::size_t width) const = 0;
		virtual Calendar calendar(std::int64_t timestamp, bool utc, rust::Str pattern) const = 0;
	};
}

namespace library {
	struct ChartText: catalog::Text {
		catalog::Text const& locale() const noexcept { return *this; }
		virtual rust::String together() const = 0;
		virtual rust::String language() const = 0;
		virtual rust::String decimal(double value, bool single) const = 0;
	};
}
