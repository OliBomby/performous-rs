#include "window.hh"
#include "performous-core/src/display.rs.h"
#include "performous-core/src/shader.rs.h"
#include "rust/cxx.h"
#include "performous-core/src/image.rs.h"

#include "config.hh"
#include "configuration.hh"
#include "game.hh"
#include "fbo.hh"
#include "log.hh"

#include <optional>

#include <SDL.h>
#include <SDL_video.h>

namespace {

	// Check the SDL2 constants used in display::context and window_placement.
	static_assert(SDL_GL_ACCELERATED_VISUAL == 15 && SDL_GL_CONTEXT_MAJOR_VERSION == 17 && SDL_GL_CONTEXT_MINOR_VERSION == 18);
	static_assert(SDL_GL_CONTEXT_PROFILE_MASK == 21 && SDL_GL_CONTEXT_PROFILE_CORE == 1);
	static_assert(SDL_GL_CONTEXT_RELEASE_BEHAVIOR == 24 && SDL_GL_CONTEXT_RELEASE_BEHAVIOR_FLUSH == 1);
	static_assert(SDL_GL_RED_SIZE == 0 && SDL_GL_GREEN_SIZE == 1 && SDL_GL_BLUE_SIZE == 2 && SDL_GL_ALPHA_SIZE == 3);
	static_assert(SDL_GL_BUFFER_SIZE == 4 && SDL_GL_DOUBLEBUFFER == 5 && SDL_GL_DEPTH_SIZE == 6);
	static_assert(SDL_WINDOW_OPENGL == 2 && SDL_WINDOW_HIDDEN == 8 && SDL_WINDOW_RESIZABLE == 32);
	static_assert(SDL_WINDOW_ALLOW_HIGHDPI == 0x2000 && SDL_WINDOWPOS_UNDEFINED == 0x1fff0000);

	static_assert(GL_VENDOR == 0x1f00 && GL_RENDERER == 0x1f01 && GL_VERSION == 0x1f02);

}

Window::Window(): m_system(desktop_sdl::initialize(shaderDriver())) {}

// Rust owns the window and context. Only GL calls and live configuration
// use the native backend during setup and mode changes.
struct Window::Backend final: display::Surface {
	Window& owner;
	explicit Backend(Window& window): owner(window) {}
	bool set_attribute(std::uint32_t id, int value) const noexcept override {
		return SDL_GL_SetAttribute(static_cast<SDL_GLattr>(id), value) == 0;
	}
	bool get_attribute(std::uint32_t id, int& value) const noexcept override {
		return SDL_GL_GetAttribute(static_cast<SDL_GLattr>(id), &value) == 0;
	}
	settings::Registry const& settings() const noexcept override { return *config.live; }
	bool viewport_array() const noexcept override { return epoxy_has_gl_extension("GL_ARB_viewport_array"); }
	int gl_version() const noexcept override { return epoxy_gl_version(); }
	display::Uniforms const& uniform_blocks() const noexcept override { return glutil::uniforms(); }
	void initialize_view(display::DrawView const& view, std::uint32_t program) const override {
		owner.updateTransforms();
		owner.clearLyricHighlight();
		// Linking changes GL_CURRENT_PROGRAM even when IDs are reused.
		owner.binding()->initialized(0);
		owner.m_blend = {};
		// All draws, framebuffers and texture uploads use the same unit.
		glActiveTexture(GL_TEXTURE0);
		owner.applyView(view, program);
	}
	rust::Vec<std::uint8_t> gl_info(std::uint32_t field) const override {
		rust::Vec<std::uint8_t> result;
		auto text = glGetString(field);
		if (text) for (; *text; ++text) result.push_back(*text);
		return result;
	}
	void read_rgb(images::Screenshot& frame) const noexcept override {
		auto size = frame.size();
		glReadPixels(0, 0, size.width, size.height, GL_RGB, GL_UNSIGNED_BYTE, frame.pixels().data());
	}
};

rust::Box<desktop::GameSession> Window::openSession(rust::Slice<std::uint8_t const> songlist) {
	return desktop::open_session(
	    {portaudio::apis(), configLabels(), *config.live},
	    {*m_system, Backend(*this), m_handles, PACKAGE " " VERSION},
	    songlist, TextRenderer{});
}

void Window::start() {
	try {
		m_system->start(Backend(*this), PACKAGE " " VERSION, m_handles);
	} catch (rust::Error const& e) {
		throw std::runtime_error(e.what());
	}
}

void Window::resetShaders() {
	try {
		m_system->build_shaders(Backend(*this), m_handles);
	} catch (rust::Error const& e) {
		throw std::runtime_error(e.what());
	}
}

void Window::blank() {
	glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
}

void Window::updateStereo(display::StereoParams const& stereo) {
	try {
		glBufferSubData(GL_UNIFORM_BUFFER, glutil::uniforms().stereo, sizeof(stereo), &stereo);
	} catch(...) {}  // Not fatal if 3d shader is missing
}

void Window::updateColor() {
	auto const& color = m_transforms.current.color;
	glBufferSubData(GL_UNIFORM_BUFFER, glutil::uniforms().color, sizeof(color), &color);
}

void Window::updateLyricHighlight(display::LyricColors const& colors) {
	glBufferSubData(GL_UNIFORM_BUFFER, glutil::uniforms().lyrics, sizeof(colors), &colors);
}

void Window::clearLyricHighlight() {
	updateLyricHighlight(display::no_highlight());
}

void Window::updateTransforms() {
	auto const& matrices = m_transforms.current;
	glBufferSubData(GL_UNIFORM_BUFFER, 0, sizeof(matrices), &matrices);
}

struct Window::Painter final: display::RenderTarget {
	Window& window;
	Game& game;
	std::optional<UseTexture> texture;

	Painter(Window& w, Game& g): window(w), game(g) {}

	void clear() noexcept override { window.blank(); }
	desktop_sdl::System& system() noexcept override { return *window.m_system; }

	display::Transforms& layers() noexcept override { return window.m_transforms; }
	void sync_layers(bool colorOnly) noexcept override {
		if (colorOnly) window.updateColor();
		else window.updateTransforms();
	}
	void release_texture() noexcept override { texture.reset(); }

	desktop::Desktop const& desktop() const noexcept override { return game.runtime(); }
	display::Overlay overlay() noexcept override {
		static TextRenderer const painter{};
		return {game.banners(), game.bannerArt(), painter, window};
	}
	std::uint32_t gl_error() const noexcept override { return glGetError(); }

	settings::Registry const& settings() const noexcept override { return *config.live; }
	bool viewport_array() const noexcept override { return Backend(window).viewport_array(); }
	void setup(display::StereoParams const& params) override {
		window.blend(textures::Blend::Alpha);
		window.updateStereo(params);
	}
	void view(display::DrawView const& view) override {
		window.applyView(view, window.programs().color);
	}
	std::unique_ptr<display::Framebuffer> make_buffer() override { return std::make_unique<FBO>(); }
	OpenGLTexture& color() { return system().buffer().resource->color(); }
	void composite(display::DrawView const& view, display::StereoParams const& params) override {
		// Keep the color attachment and texture program for both eyes.
		texture.emplace(window, color());
		window.applyView(view, window.programs().texture);
		glDisable(GL_BLEND);
		window.updateStereo(params);
	}

	void draw_eye(display::Eye const& eye) override {
		if (eye.additive) {
			glEnable(GL_BLEND);
			window.blend(textures::Blend::Additive);
		}
		glutil::GLErrorChecker glerror(display::Marker::Quad);
		color().drawBoundQuad(eye.quad, glerror);
	}
};

void Window::render(Game& game, desktop::Layer layer) {
	Painter painter(*this, game);
	try {
		desktop_sdl::render_window(painter, layer);
	} catch (rust::Error const& error) {
		throw std::runtime_error(error.what());
	} catch (...) {
		// Only a renderer Result can be recovered by the frame loop.
		std::terminate();
	}
}

void Window::applyView(display::DrawView const& view, GLuint program) {
	glutil::GLErrorChecker glerror(display::Marker::View);
	// These context defaults never change during a frame.
	if (view.initialize) {
		glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
		glDisable(GL_CULL_FACE);
		if (GL_EXT_framebuffer_sRGB) glEnable(GL_FRAMEBUFFER_SRGB);
	}
	glDisable(GL_DEPTH_TEST);
	blend(textures::Blend::Alpha);
	glEnable(GL_BLEND);
	glerror.check(display::Marker::Setup);
	bindShader(*m_binding, program);
	auto const& rect = view.screen;
	if (view.set_screen) glViewport(rect.x, rect.y, rect.width, rect.height);
	if (view.set_eyes) glViewportArrayv(1, 2, view.eyes.data());
}

void Window::swap() {
	m_system->swap();
}

void Window::resize() {
	m_system->apply_mode(*config.live);
}

void Window::screenshot() {
	m_system->screenshot(Backend(*this));
}
