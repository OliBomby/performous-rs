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
	std::uint32_t texture_error() const noexcept override { return glGetError(); }
	void filters(std::int32_t minification, std::int32_t magnification) const noexcept override {
		glTexParameteri(type(), GL_TEXTURE_MIN_FILTER, minification);
		glTexParameteri(type(), GL_TEXTURE_MAG_FILTER, magnification);
	}
	void max_level(std::uint8_t level) const noexcept override { glTexParameteri(type(), GL_TEXTURE_MAX_LEVEL, level); }
	void anisotropy(std::uint8_t value) const noexcept override { glTexParameterf(type(), GL_TEXTURE_MAX_ANISOTROPY_EXT, value); }
	void unpack_swap(bool swap) const noexcept override { glPixelStorei(GL_UNPACK_SWAP_BYTES, swap); }
	void define_empty(std::int32_t width, std::int32_t height, std::uint32_t format, std::uint32_t element) const noexcept override {
		glTexImage2D(type(), 0, static_cast<GLint>(format), width, height, 0, format, element, nullptr);
	}
	void define_image(textures::Raster const&, textures::Transfer const&) const noexcept override;
	void update_image(textures::Raster const&, textures::Transfer const&) const noexcept override;
	void generate_mipmaps() const noexcept override { glGenerateMipmap(type()); }
	void bind_texture(std::uint32_t id) const noexcept override { glBindTexture(type(), id); }
	textures::WrapErrors wrap(textures::Wrap mode, bool changed) const noexcept override { return setWrap(mode, changed); }
	textures::WrapErrors draw_glyph(std::uint32_t id, std::int32_t first, textures::Wrap mode, bool changed) const noexcept override;
};
