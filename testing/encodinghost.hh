#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

namespace encoding {
	using Wide = rust::Vec<std::uint16_t>;

	struct Search {
		virtual ~Search() = default;
		virtual void set_term(Wide term) = 0;
		virtual bool matches(Wide text) = 0;
	};
}
