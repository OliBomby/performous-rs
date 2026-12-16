#pragma once

#include "performous-core/src/settings.rs.h"

#include <utility>
#include <string>

// Native callers read a snapshot. The registry owns the live menu bindings.
struct Config {
	rust::Box<settings::Registry> live = settings::registry();
	settings::Item operator[](rust::Str name) const { return live->snapshot(name); }
	void swap(Config& other) { std::swap(live, other.live); }
};
extern Config config;

inline std::string nativeText(rust::Slice<std::uint8_t const> bytes) {
	return {bytes.begin(), bytes.end()};
}

settings::Labels const& configLabels();
