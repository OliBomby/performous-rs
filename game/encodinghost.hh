#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <string>

namespace encoding {
	using Text = rust::Slice<std::uint16_t const>;
	using Wide = rust::Vec<std::uint16_t>;

	struct Paragraph;
	struct Search {
		virtual ~Search() = default;
		virtual void set_term(Wide term) = 0;
		virtual bool matches(Wide text) = 0;
	};

#ifdef PERFORMOUS_SCRIPTED_FRAMES
	Paragraph paragraph(Text text);
#endif
}
