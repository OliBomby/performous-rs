#pragma once

#include "rust/cxx.h"
#include "performous-core/src/playlist.rs.h"
#include <stdexcept>
#include <array>
#include <memory>
#include <cstddef>
#include <cstdint>

class Game;
namespace browser { struct Loader; struct Browser; }
namespace assets { struct Backgrounds; }
namespace desktop { struct Banners; struct Desktop; }
namespace settings { struct Registry; struct Labels; }

namespace menus {
	struct Performance;

	struct PanelServices {
		Game& game;
		std::uint32_t ticks() const noexcept;
		rust::Vec<std::uint8_t> status_text() const;
	};
}
