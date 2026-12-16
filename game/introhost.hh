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
namespace settings { struct Registry; struct Labels; struct LocaleHost; }

namespace menus {
	// Only the selected shared chart still needs mutable native access.
	inline library::Chart& edit_chart(playlist::NowPlaying& playing) {
		auto const& song = playing.stage_song();
		if (!song) throw std::logic_error("Missing song for gameplay");
		return *song;
	}

	struct Performance;
	struct PanelHost;

	struct PanelServices {
		Game& game;
		std::uint32_t ticks() const noexcept;
		rust::Vec<std::uint8_t> status_text() const;
		std::unique_ptr<settings::LocaleHost> catalog() const;
	};
}
