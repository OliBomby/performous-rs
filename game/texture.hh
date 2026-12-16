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

struct GLTextures final: textures::TextureDriver {
	static constexpr GLenum type() { return GL_TEXTURE_2D; }
	std::uint32_t create_texture() const noexcept override {
		GLuint id{};
		glGenTextures(1, &id);
		return id;
	}
	void delete_texture(std::uint32_t id) const noexcept override { glDeleteTextures(1, &id); }
	static textures::WrapErrors setWrap(textures::Wrap mode, bool changed) noexcept;
	std::array<std::uint32_t, 4> upload(std::uint32_t id, textures::Raster const&, textures::Transfer const&, std::uint8_t levels) const noexcept override;
	std::array<std::uint32_t, 2> ensure_levels(std::uint32_t id, std::uint8_t levels) const noexcept override;
	void bind_texture(std::uint32_t id) const noexcept override { glBindTexture(type(), id); }
	textures::WrapErrors wrap(textures::Wrap mode, bool changed) const noexcept override { return setWrap(mode, changed); }
	textures::WrapErrors draw_glyph(std::uint32_t id, std::int32_t first, textures::Wrap mode, bool changed) const noexcept override;
};
