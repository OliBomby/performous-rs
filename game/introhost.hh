#pragma once

#include "rust/cxx.h"
#include "performous-core/src/playlist.rs.h"
#include <stdexcept>
#include <array>
#include <memory>
#include <cstddef>
#include <cstdint>

namespace notegraph { struct Painter; }
namespace desktop_sdl { struct System; }
namespace browser { struct Loader; struct BrowserView; }
namespace assets { struct Backgrounds; }
namespace desktop { struct Drawing; struct Banners; struct Desktop; }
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
	struct FrameResources;

	struct PanelAdapter {
		virtual ~PanelAdapter() = default;
		virtual notegraph::Painter const& painter() const noexcept = 0;
		virtual PanelHost access() noexcept = 0;
		virtual FrameResources panel_frame() noexcept = 0;
		virtual browser::BrowserView browser_view() noexcept = 0;
		virtual desktop::Drawing drawing() noexcept = 0;
		virtual browser::Loader const& loader() const noexcept = 0;
		virtual std::uint32_t ticks() const noexcept = 0;
		virtual rust::Vec<std::uint8_t> status_text() = 0;
		virtual std::unique_ptr<settings::LocaleHost> catalog() = 0;
		virtual desktop_sdl::System& system() noexcept = 0;
	};
}
