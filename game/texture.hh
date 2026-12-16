#pragma once

#include "graphic/glutil.hh"
#include "graphic/window.hh"

#include <array>
#include <cairo.h>

#include <algorithm>
#include <cstdint>
#include <memory>
#include <optional>
#include <stdexcept>
#include <string>
#include <vector>

class OpenGLTexture {
  public:
	OpenGLTexture(const OpenGLTexture&) = delete;
	const OpenGLTexture& operator=(const OpenGLTexture&) = delete;
	static constexpr GLenum type() { return GL_TEXTURE_2D; }
	OpenGLTexture(): m_id() { glGenTextures(1, &m_id); }
	~OpenGLTexture() { glDeleteTextures(1, &m_id); }
	GLuint id() const { return m_id; }
	void bind() const {
		glBindTexture(type(), id());
	}
	shaders::Change bindProgram(Window& window, GLuint program) const {
		glutil::GLErrorChecker glerror(display::Marker::Texture);
		bind();
		return bindShader(window.binding(), program);
	}
	void drawQuad(Window& window, textures::Quad const& quad) const;
	void setWrap(textures::Wrap mode, glutil::GLErrorChecker& glerror) const;
	void drawBoundQuad(textures::Quad const& quad, glutil::GLErrorChecker& glerror) const;
  private:
	GLuint m_id;
	mutable GLint m_wrap = 0;
};

/** @short A RAII wrapper for binding to a texture (using it, modifying it) **/
class UseTexture {
  public:
	UseTexture(const UseTexture&) = delete;
	const UseTexture& operator=(const UseTexture&) = delete;
	/// constructor
	UseTexture(Window& window, OpenGLTexture const& tex):
	  UseTexture(window, window.programs().texture, tex) {}
	UseTexture(Window& window, GLuint program, OpenGLTexture const& tex):
	  m_shader(window.binding(), tex.bindProgram(window, program)) {}

  private:
	UseShader m_shader;
};

inline void OpenGLTexture::drawQuad(Window& window, textures::Quad const& quad) const {
	glutil::GLErrorChecker glerror(display::Marker::Quad);
	UseTexture texture(window, *this);
	drawBoundQuad(quad, glerror);
}

inline void OpenGLTexture::drawBoundQuad(textures::Quad const& quad, glutil::GLErrorChecker& glerror) const {
	setWrap(quad.wrap, glerror);
	glutil::drawVertices(GL_TRIANGLE_STRIP, quad.vertices.data(), 4);
}

inline void OpenGLTexture::setWrap(textures::Wrap mode, glutil::GLErrorChecker& glerror) const {
	glerror.check(display::Marker::Bound);
	// Wrapping belongs to this texture ID, independent of the bound unit.
	auto const wrap = static_cast<GLint>(mode);
	if (m_wrap != wrap) {
		glTexParameteri(type(), GL_TEXTURE_WRAP_S, wrap);
		glTexParameteri(type(), GL_TEXTURE_WRAP_T, wrap);
		glerror.check(display::Marker::Wrap);
		m_wrap = wrap;
	}
}

/**
* @short High level texture/image wrapper on top of OpenGLTexture
**/
class Texture: public OpenGLTexture, public textures::ImageTarget {
public:
	textures::Storage storage{};
	Texture() = default;
	static std::shared_ptr<Texture> open(rust::Slice<std::uint8_t const> file);
	/// loads texture into buffer
	void load(textures::Raster const& bitmap, bool isText = false, std::uint8_t levels = 4);
	void ensureLevels(std::uint8_t levels);
private:
	void upload(textures::Raster const& frame) override { load(frame); }
	std::optional<rust::Box<textures::Ticket>> m_load;
};

