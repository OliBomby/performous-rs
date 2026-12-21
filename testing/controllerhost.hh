#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

namespace input {
	// Reference for the Rust controller and MIDI expression tests.
	struct NativePattern {
		virtual ~NativePattern() = default;
		virtual bool matches(rust::Slice<std::uint8_t const> name) const = 0;
	};
	std::unique_ptr<NativePattern> compile_pattern(rust::Str expression);
}
