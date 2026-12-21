#pragma once

#include "fs.hh"
#include "rust/cxx.h"
#include "performous-core/src/assets.rs.h"

namespace assets {
	// Paths are raw native bytes on Unix and UTF-8 on Windows.
	inline fs::path path(rust::Slice<std::uint8_t const> value) {
		if (value.empty()) return {};
		auto first = reinterpret_cast<char const*>(value.data());
		return fs::u8path(first, first + value.size());
	}
	inline rust::Slice<std::uint8_t const> bytes(std::string const& name) {
		return {reinterpret_cast<std::uint8_t const*>(name.data()), name.size()};
	}
	inline fs::path path(Name const& name) {
		return path({name.bytes.data(), name.bytes.size()});
	}
}
