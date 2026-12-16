#pragma once

#include "application.hh"
#include "glshader.hh"
#include "performous-core/src/sdl.rs.h"

#include <cstdint>
#include <memory>

namespace desktop { struct GameSetup; enum class Layer: std::uint8_t; }
class Game;

namespace display {
	desktop::GameSetup game_setup();

	// One target per caller. A nested panel draw must not borrow the
	// target used to draw the active screen.
	class Target final: public display::RenderTarget {
		Game& game;
	public:
		explicit Target(Game& owner): game(owner) {}
		desktop::Drawing drawing() noexcept;
		void clear() noexcept override;
		desktop_sdl::System& system() noexcept override;
		display::Overlay overlay() noexcept override;
		void setup(std::size_t offset, display::StereoParams const& params) noexcept override;
		display::ViewErrors view(display::DrawView const& view) noexcept override;
		std::unique_ptr<display::Framebuffer> make_buffer() override;
		display::ViewErrors composite(display::DrawView const& view, std::size_t offset, display::StereoParams const& params) noexcept override;
		void additive() noexcept override { glEnable(GL_BLEND); }
	};
}
