#pragma once


#include <utility>
#include <string>

#include "performous-core/src/settings/locale.rs.h"
#include "performous-core/src/settings.rs.h"

// Each test can replace its registry without changing the desktop registry.
struct Config {
	rust::Box<settings::Registry> live = settings::registry();
	settings::Registry const& get() const noexcept { return *live; }
	void swap(Config& other) { std::swap(live, other.live); }
	settings::Item operator[](rust::Str name) const { return get().snapshot(name); }
};
inline Config config;
