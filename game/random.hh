#pragma once

#include <array>
#include <cstdint>
#include <cstdlib>
#include <algorithm>
#include <random>
#include "rust/cxx.h"

namespace platform {
	inline std::uint32_t shuffle_seed() { return std::random_device{}(); }

	inline bool paired_shuffle() noexcept {
#if defined(__GLIBCXX__) && _GLIBCXX_RELEASE >= 11 && !defined(_GLIBCXX_PARALLEL)
		return true;
#else
		return false;
#endif
	}

	// Reference for tests and fallback for other standard libraries.
	// The engine sees only indices. Entries and their owners stay in Rust.
	inline void native_shuffle(rust::Slice<std::size_t> order, std::uint32_t seed) {
		std::shuffle(order.begin(), order.end(), std::mt19937(seed));
	}

	inline std::array<std::int32_t, 2> random_sample() noexcept {
		return {std::rand(), RAND_MAX};
	}
}
