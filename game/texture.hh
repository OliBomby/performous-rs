#pragma once

#include "performous-core/src/textures.rs.h"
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
	textures::WrapErrors setWrap(textures::Wrap mode, bool changed) const noexcept;
  private:
	GLuint m_id;
};

inline textures::WrapErrors OpenGLTexture::setWrap(textures::Wrap mode, bool changed) const noexcept {
	textures::WrapErrors errors{glGetError(), 0};
	if (changed) {
		glTexParameteri(type(), GL_TEXTURE_WRAP_S, static_cast<GLint>(mode));
		glTexParameteri(type(), GL_TEXTURE_WRAP_T, static_cast<GLint>(mode));
		errors.wrap = glGetError();
	}
	return errors;
}

class Texture final: public OpenGLTexture, public textures::DeviceTexture {
public:
	std::array<std::uint32_t, 4> upload(textures::Raster const&, textures::Transfer const&, std::uint8_t levels) const noexcept override;
	std::array<std::uint32_t, 2> ensure_levels(std::uint8_t levels) const noexcept override;
	void bind_texture() const noexcept override { bind(); }
	textures::WrapErrors wrap(textures::Wrap mode, bool changed) const noexcept override { return setWrap(mode, changed); }
	textures::WrapErrors draw_glyph(std::int32_t first, textures::Wrap mode, bool changed) const noexcept override;
};
