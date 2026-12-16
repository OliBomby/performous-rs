#pragma once

#include "rust/cxx.h"
#include "performous-core/src/web.rs.h"
#include <cstdint>

namespace remote {
#ifdef PERFORMOUS_CORE_ONLY
	inline rust::Vec<std::uint8_t> asset(rust::Str) { return {}; }
	inline rust::Vec<Translation> language() { return {}; }
#else
	rust::Vec<std::uint8_t> asset(rust::Str path);
	rust::Vec<Translation> language();
#endif
}
