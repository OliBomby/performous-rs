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
