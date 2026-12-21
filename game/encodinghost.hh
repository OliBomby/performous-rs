#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <string>

namespace encoding {
	using Text = rust::Slice<std::uint16_t const>;
	using Wide = rust::Vec<std::uint16_t>;

	struct Paragraph;
	struct Codecs;
	struct Search {
		virtual ~Search() = default;
		virtual Codecs const& codecs() const noexcept = 0;
		virtual void set_term(Wide term) = 0;
		virtual bool matches(Wide text) = 0;
	};

	struct Codecs {
		virtual ~Codecs() = default;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual Paragraph paragraph(Text) const = 0;
#endif
	};
}
