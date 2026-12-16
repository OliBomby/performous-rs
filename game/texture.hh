#pragma once

#include "graphic/glutil.hh"
#include "graphic/window.hh"

#include <array>
#include <cairo.h>

#include <algorithm>
#include <cstdint>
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
	void setWrap(textures::Wrap mode) const;
	void drawBoundQuad(textures::Quad const& quad) const;
  private:
	GLuint m_id;
	mutable textures::Sampler m_sampler{};
};

inline void OpenGLTexture::drawBoundQuad(textures::Quad const& quad) const {
	setWrap(quad.wrap);
	glutil::drawVertices(GL_TRIANGLE_STRIP, quad.vertices.data(), 4);
}

inline void OpenGLTexture::setWrap(textures::Wrap mode) const {
	if (m_sampler.select_wrap(mode, glGetError())) {
		glTexParameteri(type(), GL_TEXTURE_WRAP_S, m_sampler.wrap);
		glTexParameteri(type(), GL_TEXTURE_WRAP_T, m_sampler.wrap);
		display::report_marker(display::Marker::Wrap, glGetError());
	}
}

/**
* @short High level texture/image wrapper on top of OpenGLTexture
**/
class Texture: public OpenGLTexture, public textures::ImageTarget {
public:
	textures::Storage storage{};
	Texture() = default;
	/// loads texture into buffer
	void load(textures::Raster const& bitmap, bool isText = false, std::uint8_t levels = 4);
	void ensureLevels(std::uint8_t levels);
private:
	void upload(textures::Raster const& frame) override { load(frame); }
};

