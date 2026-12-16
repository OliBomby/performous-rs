#pragma once

#include "rust/cxx.h"
#include <memory>

namespace playlist { struct Queue; }
namespace browser { struct Library; }

namespace desktop {
	struct GameSetup;
	struct LiveHost;
	GameSetup game_setup();
	std::unique_ptr<LiveHost> attach_game(rust::Box<playlist::Queue>, rust::Box<browser::Library>) noexcept;
}
