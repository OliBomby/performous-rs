#pragma once

#include "performous-core/src/textures.rs.h"
#include "performous-core/src/display.rs.h"
#include <epoxy/gl.h>
#include <string>
#include <iostream>
#include <vector>

namespace glutil {

	// For operations with no nested draws. Keep the driver checks at
	// each boundary, passing the literal labels to Rust only on error.
	class DirectCheck {
		char const* operation;
		void report(display::Diagnostic action, char const* point = "") const {
			if (auto error = glGetError()) display::report_step(operation, action, point, error);
		}
	public:
		explicit DirectCheck(char const* name): operation(name) { report(display::Diagnostic::Enter); }
		DirectCheck(DirectCheck const&) = delete;
		DirectCheck& operator=(DirectCheck const&) = delete;
		~DirectCheck() { report(display::Diagnostic::Leave); }
		void check(char const* point) const { report(display::Diagnostic::Checkpoint, point); }
	};
}

