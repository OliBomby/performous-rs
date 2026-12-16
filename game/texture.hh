#pragma once

#include "performous-core/src/textures.rs.h"
#include <epoxy/gl.h>

#include <array>
#include <cairo.h>

#include <algorithm>
#include <cstdint>
#include <stdexcept>
#include <string>
#include <vector>

class Texture final: public textures::DeviceTexture {
	GLuint m_id{};
	static constexpr GLenum type() { return GL_TEXTURE_2D; }
	void bind() const noexcept { glBindTexture(type(), m_id); }

public:
	Texture(const Texture&) = delete;
	Texture& operator=(const Texture&) = delete;
	Texture() { glGenTextures(1, &m_id); }
	~Texture() override { glDeleteTextures(1, &m_id); }
	static textures::WrapErrors setWrap(textures::Wrap mode, bool changed) noexcept;
	std::array<std::uint32_t, 4> upload(textures::Raster const&, textures::Transfer const&, std::uint8_t levels) const noexcept override;
	std::array<std::uint32_t, 2> ensure_levels(std::uint8_t levels) const noexcept override;
	void bind_texture() const noexcept override { bind(); }
	textures::WrapErrors wrap(textures::Wrap mode, bool changed) const noexcept override { return setWrap(mode, changed); }
	textures::WrapErrors draw_glyph(std::int32_t first, textures::Wrap mode, bool changed) const noexcept override;
};
