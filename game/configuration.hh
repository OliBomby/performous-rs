#pragma once

#include "performous-core/src/settings/locale.rs.h"

#include <utility>
#include <string>

#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include "performous-core/src/settings.rs.h"

// The native fixtures can replace their registry between cases. The
// desktop borrows the one installed by Rust after startup validation.
struct Config {
#ifdef PERFORMOUS_TEST_HOST
	rust::Box<settings::Registry> live = settings::registry();
	settings::Registry const& get() const noexcept { return *live; }
	void swap(Config& other) { std::swap(live, other.live); }
#else
	settings::Registry const& get() const noexcept {
		static auto const& registry = settings::desktop_settings();
		return registry;
	}
#endif
	settings::Item operator[](rust::Str name) const { return get().snapshot(name); }
};
inline Config config;
#endif

inline std::string nativeText(rust::Slice<std::uint8_t const> bytes) {
	return {bytes.begin(), bytes.end()};
}
