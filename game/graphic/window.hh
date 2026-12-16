#pragma once

#include "application.hh"
#include "glshader.hh"
#include "glutil.hh"
#include "performous-core/src/sdl.rs.h"

#include <cstdint>
#include <memory>

namespace desktop { struct GameSession; enum class Layer: std::uint8_t; }
class Game;

/// handles the window
class Window final: public cli::TestWindow {

  public:
	Window();

	void start() override;
	rust::Box<desktop::GameSession> openSession(rust::Slice<std::uint8_t const> songlist);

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
		Window& draw_window() noexcept override { return window; }
		display::Overlay overlay() noexcept override;
		void setup(display::StereoParams const& params) override { window.updateStereo(params); }
		display::ViewErrors view(display::DrawView const& view) noexcept override { return window.applyView(view); }
		std::unique_ptr<display::Framebuffer> make_buffer() override;
		display::ViewErrors composite(display::DrawView const& view, display::StereoParams const& params) noexcept override;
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

	shaders::Handles const& programs() const { return m_binding.handles; }
	shaders::Binding& binding() noexcept { return m_binding; }
	void resetShaders();
	void updateColor();
	void updateLyricHighlight(display::LyricColors const& colors);
	void updateTransforms();

  private:
	friend struct TextRenderer;
	static display::ViewErrors applyView(display::DrawView const& view) noexcept;
	void updateStereo(display::StereoParams const& stereo);

	struct Backend;

	display::Transforms m_transforms = display::transforms();
	rust::Box<desktop_sdl::System> m_system;
	shaders::Binding m_binding{};
};
