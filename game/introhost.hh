#pragma once

#include "rust/cxx.h"
#include "performous-core/src/playlist.rs.h"
#include <cstdint>

namespace menus {
	struct Performance;

#ifdef PERFORMOUS_CORE_ONLY
	inline std::uint32_t ticks() noexcept { return 0; }
#else
	std::uint32_t ticks() noexcept;
#endif
}
