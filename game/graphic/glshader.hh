#pragma once

#include "glutil.hh"
#include "performous-core/src/shader.rs.h"
#include <memory>

std::unique_ptr<shaders::Driver> shaderDriver();

inline shaders::Change bindShader(shaders::Binding& binding, GLuint program) {
	auto change = binding.select(program);
	if (change.changed) {
		glutil::DirectCheck ec("Shader::bind");
		glUseProgram(program);
	}
	return change;
}

inline void restoreShader(shaders::Binding& binding, shaders::Change const& saved) noexcept {
	if (binding.restore(saved)) glUseProgram(binding.active);
}

/// Restore the previous program after drawing a textured or colored object.
struct UseShader {
	UseShader(shaders::Binding& binding, GLuint program):
	  UseShader(binding, bindShader(binding, program)) {}
	UseShader(shaders::Binding& binding, shaders::Change saved) noexcept:
	  m_binding(binding), m_saved(saved) {}
	UseShader(UseShader const&) = delete;
	UseShader& operator=(UseShader const&) = delete;
	~UseShader() {
		restoreShader(m_binding, m_saved);
	}

private:
	shaders::Binding& m_binding;
	shaders::Change m_saved;
};
