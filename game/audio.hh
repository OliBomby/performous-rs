#pragma once

#include "performous-core/src/devices.rs.h"

namespace cli { struct AudioProbe; }
namespace portaudio {
	cli::AudioProbe probe() noexcept;
	devices::Discovery const& apis() noexcept;
}
