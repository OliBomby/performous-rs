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

	void render(Game& game, desktop::Layer layer);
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
	void applyView(display::DrawView const& view);
	void updateStereo(display::StereoParams const& stereo);

	struct Backend;
	struct Painter;

	display::Transforms m_transforms = display::transforms();
	rust::Box<desktop_sdl::System> m_system;
	shaders::Binding m_binding{};
};
