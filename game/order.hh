#pragma once

#include "rust/cxx.h"
#include <algorithm>
#include <cstddef>

namespace platform {
	// Detect the actual STL, which may differ from the Rust target.
	inline bool libcxx_order() noexcept {
#if defined(_LIBCPP_VERSION)
		return true;
#else
		return false;
#endif
	}

	// Older libc++ releases use a different permutation of tied keys.
	inline bool libcxx_introsort() noexcept {
#if defined(_LIBCPP_VERSION) && _LIBCPP_VERSION >= 180000 && !defined(_LIBCPP_DEBUG_RANDOMIZE_UNSPECIFIED_STABILITY)
		return true;
#else
		return false;
#endif
	}

	inline bool gnu_order() noexcept {
#if defined(__GLIBCXX__) && !defined(_GLIBCXX_PARALLEL)
		return true;
#else
		return false;
#endif
	}

	// Reference for tests and tie ordering on other standard libraries.
	template<class Key> rust::Vec<std::size_t> native_order(rust::Slice<Key const> keys) {
		rust::Vec<std::size_t> order;
		order.reserve(keys.size());
		for (std::size_t i = 0; i < keys.size(); ++i) order.push_back(i);
		std::sort(order.begin(), order.end(), [&](std::size_t a, std::size_t b) {
			auto const& x = keys[a].bytes;
			auto const& y = keys[b].bytes;
			return std::lexicographical_compare(x.begin(), x.end(), y.begin(), y.end());
		});
		return order;
	}
}

namespace dance {
	template<class Step> void sort_steps(rust::Slice<Step> steps) {
		std::sort(steps.begin(), steps.end(), [](auto const& a, auto const& b) { return a.end < b.end; });
	}
}
