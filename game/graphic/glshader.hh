#pragma once

#include <epoxy/gl.h>
#include "performous-core/src/shader.rs.h"
#include <memory>

std::unique_ptr<shaders::Driver> shaderDriver();
