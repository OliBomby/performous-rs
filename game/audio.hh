#pragma once

#include "performous-core/src/devices.rs.h"

namespace portaudio {
	devices::Discovery const& apis() noexcept;
}
