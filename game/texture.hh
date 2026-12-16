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
  private:
	GLuint m_id;
	mutable textures::Sampler m_sampler{};
};

inline void OpenGLTexture::setWrap(textures::Wrap mode) const {
	if (m_sampler.select_wrap(mode, glGetError())) {
		glTexParameteri(type(), GL_TEXTURE_WRAP_S, m_sampler.wrap);
		glTexParameteri(type(), GL_TEXTURE_WRAP_T, m_sampler.wrap);
		display::report_marker(display::Marker::Wrap, glGetError());
	}
}

class Texture final: public OpenGLTexture, public textures::DeviceTexture {
public:
	void upload(textures::Raster const&, textures::Transfer const&, std::uint8_t levels) const override;
	void ensure_levels(std::uint8_t levels) const override;
	void bind_texture() const noexcept override { bind(); }
	void wrap(textures::Wrap mode) const noexcept override { setWrap(mode); }
	void draw_glyph(std::int32_t first) const noexcept override;
};
