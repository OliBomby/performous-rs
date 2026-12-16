#pragma once

#include "configuration.hh"
#include "log.hh"

#include <climits>
#include <cstdint>
#include "performous-core/src/input.rs.h"
#include <iostream>
#include <memory>
#include <stdexcept>
#include <utility>
#include <vector>

namespace input {
	std::unique_ptr<ControllerHost> ports();
#ifdef USE_PORTMIDI
	inline constexpr bool midiEnabled = true;
#else
	inline constexpr bool midiEnabled = false;
#endif
}
