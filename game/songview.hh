#pragma once

#include "rust/cxx.h"
#include <stdexcept>

namespace browser {
	struct Key;
#if defined(_WIN32) && !defined(__MINGW32__)
#ifdef PERFORMOUS_CORE_ONLY
	inline void sort_paths(rust::Slice<Key>) {
		throw std::runtime_error("Missing native path comparator");
	}
#else
	void sort_paths(rust::Slice<Key>);
#endif
#endif
}
