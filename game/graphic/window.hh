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
	/// swaps buffers
	void swap() override;
	desktop::EventSource& events() noexcept override { return m_system->events(); }
	/// Resize window (contents) / toggle full screen according to config.
	void resize();
	/// take a screenshot
	void screenshot();

	shaders::Handles const& programs() const { return m_handles; }
	std::shared_ptr<shaders::Binding> const& binding() const { return m_binding; }
	void resetShaders();
	void blend(textures::Blend mode) {
		if (m_blend.blend(mode)) glBlendFunc(m_blend.source, m_blend.destination);
	}
	void updateColor();
	void updateLyricHighlight(display::LyricColors const& colors);
	/// Disable lyric recolouring: core.frag recolours texels matching origFill/origStroke, and no texel can match a negative colour (issue #723)
	void clearLyricHighlight();
	void updateTransforms();

  private:
	friend struct TextRenderer;
	void applyView(display::DrawView const& view, GLuint program);
	void updateStereo(display::StereoParams const& stereo);

	struct Backend;
	struct Painter;

	display::Transforms m_transforms = display::transforms();
	rust::Box<desktop_sdl::System> m_system;
	shaders::Handles m_handles{};
	textures::BlendState m_blend{};
	// Batch guards can span several primitive calls. They share only this
	// context's binding state and never retain the window itself.
	std::shared_ptr<shaders::Binding> m_binding = std::make_shared<shaders::Binding>();
};
