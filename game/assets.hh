#pragma once

#include "fs.hh"
#include "rust/cxx.h"
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include "performous-core/src/assets.rs.h"
#endif

namespace assets {
	// Paths are raw native bytes on Unix and UTF-8 on Windows.
	inline fs::path path(rust::Slice<std::uint8_t const> value) {
		if (value.empty()) return {};
		auto first = reinterpret_cast<char const*>(value.data());
		return fs::u8path(first, first + value.size());
	}
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	inline rust::Slice<std::uint8_t const> bytes(std::string const& name) {
		return {reinterpret_cast<std::uint8_t const*>(name.data()), name.size()};
	}
	inline fs::path path(Name const& name) {
		return path({name.bytes.data(), name.bytes.size()});
	}
#endif
}
