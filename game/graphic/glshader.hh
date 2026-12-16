#pragma once

#include "glutil.hh"
#include "performous-core/src/shader.rs.h"
#include <memory>

std::unique_ptr<shaders::Driver> shaderDriver();

inline shaders::Change bindShader(shaders::Binding& binding, GLuint program) {
	auto change = binding.select(program);
	if (change.changed) {
		glutil::GLErrorChecker ec("Shader::bind");
		glUseProgram(program);
	}
	return change;
}

/// Restore the previous program after drawing a textured or colored object.
struct UseShader {
	UseShader(std::shared_ptr<shaders::Binding> const& binding, GLuint program):
	  m_binding(binding), m_saved(bindShader(*binding, program)) {}
	UseShader(UseShader const&) = delete;
	UseShader& operator=(UseShader const&) = delete;
	~UseShader() {
		if (m_binding->restore(m_saved)) glUseProgram(m_binding->active);
	}

private:
	std::shared_ptr<shaders::Binding> m_binding;
	shaders::Change m_saved;
};
