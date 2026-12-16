#pragma once

// Keep ICU's public C ABI and the element type of Rust UTF-16 slices.
#define U_SHOW_CPLUSPLUS_API 0
#define UCHAR_TYPE uint16_t
#include <unicode/ucol.h>
#include <cstdint>
#include <limits>
#include <stdexcept>
#include <string>

namespace encoding {
	inline std::int32_t length(std::size_t n) {
		if (n > std::numeric_limits<std::int32_t>::max()) throw std::length_error("unicode/error: Text too long");
		return static_cast<std::int32_t>(n);
	}

	inline std::string diagnostic(UErrorCode error) {
		return std::to_string(error) + ": " + u_errorName(error);
	}
}
