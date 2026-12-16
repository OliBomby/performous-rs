#pragma once

#include "performous-core/src/textures.rs.h"
#include "performous-core/src/display.rs.h"
#include <epoxy/gl.h>
#include <string>
#include <iostream>
#include <vector>

namespace glutil {

	using VertexInfo = textures::Vertex;
	display::Uniforms const& uniforms();

	// Rust produces the interleaved vertices for every draw.
	void drawVertices(GLint mode, VertexInfo const* vertices, GLsizei count);

	/// Wrapper struct for RAII
	struct UseDepthTest {
		/// enable depth test (for 3d objects)
		UseDepthTest() {
			glClear(GL_DEPTH_BUFFER_BIT);
			glEnable(GL_DEPTH_TEST);
		}
		~UseDepthTest() {
			glDisable(GL_DEPTH_TEST);
		}
	};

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

	/// Keep enclosing draws on the Rust diagnostic stack for nested errors.
	class GLErrorChecker {
	public:
		explicit GLErrorChecker(display::Marker point) { check(point); }
		GLErrorChecker(GLErrorChecker const&) = delete;
		GLErrorChecker& operator=(GLErrorChecker const&) = delete;
		~GLErrorChecker() { check(display::Marker::End); }
		void check(display::Marker point) { display::report_marker(point, glGetError()); }
	};
}


