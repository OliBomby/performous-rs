#include "window.hh"
#include "glshader.hh"
#include "performous-core/src/display.rs.h"
#include "performous-core/src/shader.rs.h"
#include "rust/cxx.h"

#include "config.hh"
#include "game.hh"
#include "texture.hh"
#include "log.hh"

#include <cstring>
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

	static_assert(GL_COLOR_ATTACHMENT0 == 0x8ce0 && GL_RGBA == 0x1908 && GL_FLOAT == 0x1406);
	static_assert(GL_DEPTH_ATTACHMENT == 0x8d00 && GL_DEPTH_COMPONENT == 0x1902 && GL_UNSIGNED_INT == 0x1405);
	static_assert(GL_VENDOR == 0x1f00 && GL_RENDERER == 0x1f01 && GL_VERSION == 0x1f02);

}

// Rust owns the window and context. The backend exposes raw GL calls.
struct WindowSurface final: display::Surface {
	void blank() const noexcept override { glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT); }
	void setup(std::size_t offset, display::StereoParams const& params) const noexcept override {
		glBufferSubData(GL_UNIFORM_BUFFER, offset, sizeof(params), &params);
	}
	display::ViewErrors view(display::DrawView const& view) const noexcept override;
	display::BufferNames create_buffer() const noexcept override {
		display::BufferNames names{};
		glGenTextures(1, &names.color);
		glGenTextures(1, &names.depth);
		glGenFramebuffers(1, &names.framebuffer);
		return names;
	}
	void delete_buffer(display::BufferNames names) const noexcept override {
		if (glIsFramebuffer(names.framebuffer)) glDeleteFramebuffers(1, &names.framebuffer);
		glDeleteTextures(1, &names.depth);
		glDeleteTextures(1, &names.color);
	}
	void bind_framebuffer(std::uint32_t id) const noexcept override { glBindFramebuffer(GL_FRAMEBUFFER, id); }
	void bind_attachment(std::uint32_t texture) const noexcept override { glBindTexture(GL_TEXTURE_2D, texture); }
	textures::WrapErrors wrap_attachment(textures::Wrap mode, bool changed) const noexcept override {
		return GLTextures::setWrap(mode, changed);
	}
	void allocate_attachment(std::uint32_t texture, display::Attachment part, display::Extent size) const noexcept override {
		bind_attachment(texture);
		glTexImage2D(GL_TEXTURE_2D, 0, static_cast<GLint>(part.format),
		             static_cast<GLsizei>(size.width), static_cast<GLsizei>(size.height),
		             0, part.format, part.element, nullptr);
		glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAX_LEVEL, 0);
	}
	void attach(std::uint32_t texture, std::uint32_t target) const noexcept override {
		glFramebufferTexture2D(GL_DRAW_FRAMEBUFFER, target, GL_TEXTURE_2D, texture, 0);
	}
	void enable_blend(bool enabled) const noexcept override {
		if (enabled) glEnable(GL_BLEND);
		else glDisable(GL_BLEND);
	}
	bool set_attribute(std::uint32_t id, int value) const noexcept override {
		return SDL_GL_SetAttribute(static_cast<SDL_GLattr>(id), value) == 0;
	}
	bool get_attribute(std::uint32_t id, int& value) const noexcept override {
		return SDL_GL_GetAttribute(static_cast<SDL_GLattr>(id), &value) == 0;
	}
	display::Extensions extensions() const noexcept override {
		return {epoxy_has_gl_extension("GL_ARB_viewport_array"),
		        epoxy_has_gl_extension("GL_EXT_texture_filter_anisotropic")};
	}
	int gl_version() const noexcept override { return epoxy_gl_version(); }
	display::ViewErrors initialize_view(display::DrawView const& view,
	                                    display::Matrices const& matrices, std::size_t lyricsOffset, display::LyricColors const& colors) const noexcept override {
		glBufferSubData(GL_UNIFORM_BUFFER, 0, sizeof(matrices), &matrices);
		glBufferSubData(GL_UNIFORM_BUFFER, lyricsOffset, sizeof(colors), &colors);
		// All draws, framebuffers and texture uploads use the same unit.
		glActiveTexture(GL_TEXTURE0);
		return this->view(view);
	}
	rust::Slice<std::uint8_t const> gl_info(std::uint32_t field) const noexcept override {
		auto text = glGetString(field);
		if (!text) return {};
		return {text, std::strlen(reinterpret_cast<char const*>(text))};
	}
};

desktop::GameSetup display::game_setup() {
	static WindowSurface const surface;
	static TextRenderer const painter{};
	return {shaderDriver(), surface, PACKAGE " " VERSION, painter};
}

display::ViewErrors WindowSurface::view(display::DrawView const& view) const noexcept {
	display::ViewErrors errors{};
	errors.entry = glGetError();
	// These context defaults never change during a frame.
	if (view.initialize) {
		glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
		glDisable(GL_CULL_FACE);
		if (GL_EXT_framebuffer_sRGB) glEnable(GL_FRAMEBUFFER_SRGB);
	}
	glDisable(GL_DEPTH_TEST);
	if (view.set_blend) glBlendFunc(view.factors.source, view.factors.destination);
	glEnable(GL_BLEND);
	errors.setup = glGetError();
	if (view.bind) {
		errors.bind = glGetError();
		glUseProgram(view.program);
		errors.bound = glGetError();
	}
	auto const& rect = view.screen;
	if (view.set_screen) glViewport(rect.x, rect.y, rect.width, rect.height);
	if (view.set_eyes) glViewportArrayv(1, 2, view.eyes.data());
	errors.finish = glGetError();
	return errors;
}

bool desktop_sdl::read_rgb(std::int32_t width, std::int32_t height, rust::Slice<std::uint8_t> pixels) noexcept {
	if (width <= 0 || height <= 0) return false;
	// GL_PACK_ALIGNMENT defaults to four bytes for each row.
	auto stride = (3ULL * width + 3) & ~3ULL;
	if (pixels.size() < stride * height) return false;
	glReadPixels(0, 0, width, height, GL_RGB, GL_UNSIGNED_BYTE, pixels.data());
	return true;
}
