#pragma once

#include "glutil.hh"
#include "performous-core/src/shader.rs.h"
#include <memory>

std::unique_ptr<shaders::Driver> shaderDriver();

inline void useProgram(GLuint program) {
	glutil::DirectCheck ec("Shader::bind");
	glUseProgram(program);
}
