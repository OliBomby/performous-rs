#pragma once

#include "rust/cxx.h"
#include <algorithm>
#include <random>
#include <cstddef>

namespace platform {
	inline void native_shuffle(rust::Slice<std::size_t> order, std::uint32_t seed) {
		std::shuffle(order.begin(), order.end(), std::mt19937(seed));
	}

	inline std::uint64_t native_choice(std::uint32_t seed, std::uint64_t count) {
		std::mt19937 rng(seed);
		return std::uniform_int_distribution<std::uint64_t>(0, count - 1)(rng);
	}

	// Reference for tests and tie ordering on other standard libraries.
	template<class Less> rust::Vec<std::size_t> permutation(std::size_t size, Less less) {
		rust::Vec<std::size_t> order;
		order.reserve(size);
		for (std::size_t i = 0; i < size; ++i) order.push_back(i);
		std::sort(order.begin(), order.end(), less);
		return order;
	}

	template<class Key> rust::Vec<std::size_t> native_order(rust::Slice<Key const> keys) {
		return permutation(keys.size(), [&](std::size_t a, std::size_t b) {
			auto const& x = keys[a].bytes;
			auto const& y = keys[b].bytes;
			return std::lexicographical_compare(x.begin(), x.end(), y.begin(), y.end());
		});
	}

	inline rust::Vec<std::size_t> native_step_order(rust::Slice<double const> ends) {
		return permutation(ends.size(), [&](std::size_t a, std::size_t b) { return ends[a] < ends[b]; });
	}
}
