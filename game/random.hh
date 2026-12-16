#pragma once

#include <array>
#include <cstdint>
#include <cstdlib>

namespace platform {
#ifdef _WIN32
	std::uint32_t shuffle_seed();
#endif

	inline std::array<std::int32_t, 2> random_sample() noexcept {
		return {std::rand(), RAND_MAX};
	}
}
