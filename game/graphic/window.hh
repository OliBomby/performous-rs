#pragma once

#include "application.hh"
#include "glshader.hh"
#include "performous-core/src/sdl.rs.h"

#include <cstdint>
#include <memory>

namespace desktop { struct GameSetup; enum class Layer: std::uint8_t; }
class Game;

/// handles the window
class Window final: public cli::TestWindow {

  public:
	Window();
	explicit Window(rust::Box<desktop_sdl::System> system): m_system(std::move(system)) {}

	desktop_sdl::WindowSetup window_setup() noexcept override;
	static desktop::GameSetup game_setup();

	// One target per caller. A nested panel draw must not borrow the
	// target used to draw the active screen.
	class Target final: public display::RenderTarget {
		Window& window;
		Game& game;
	public:
		Target(Window& w, Game& g): window(w), game(g) {}
		desktop::Drawing drawing() noexcept;
		void clear() noexcept override { window.blank(); }
		desktop_sdl::System& system() noexcept override { return window.system(); }
		display::Overlay overlay() noexcept override;
		void setup(std::size_t offset, display::StereoParams const& params) noexcept override;
		display::ViewErrors view(display::DrawView const& view) noexcept override { return window.applyView(view); }
		std::unique_ptr<display::Framebuffer> make_buffer() override;
		display::ViewErrors composite(display::DrawView const& view, std::size_t offset, display::StereoParams const& params) noexcept override;
		void additive() noexcept override { glEnable(GL_BLEND); }
	};

	/// clears window
	void blank() override;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	void swap() override { m_system->swap(); }
	desktop::EventSource& events() noexcept override { return m_system->events(); }
	desktop_sdl::System& system() noexcept { return *m_system; }
#else
	desktop_sdl::System& system() noexcept override { return *m_system; }
#endif

  private:
	static display::ViewErrors applyView(display::DrawView const& view) noexcept;

	struct Backend;
	static Backend const& backend() noexcept;

	rust::Box<desktop_sdl::System> m_system;
};
