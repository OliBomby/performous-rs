#include "texture.hh"

#include "performous-core/src/display.rs.h"
#include "texturedecode.hh"

#include <stdexcept>

#ifdef PERFORMOUS_SCRIPTED_FRAMES
// The desktop has no additional image decoders. The queue tests link a
// synthetic decoder here so their jobs never depend on an installed theme.
bool textures::decode_other(Bytes, Raster&) { return false; }
#endif

static_assert(GL_EXT_framebuffer_sRGB && GL_SRGB_ALPHA == 0x8c42 && GL_RGBA == 0x1908);
static_assert(static_cast<GLint>(textures::Wrap::Clamp) == GL_CLAMP_TO_EDGE);
static_assert(static_cast<GLint>(textures::Wrap::Repeat) == GL_REPEAT);

std::array<std::uint32_t, 4> GLTextures::upload(std::uint32_t id, textures::Raster const& bitmap, textures::Transfer const& transfer, std::uint8_t levels) const noexcept {
	std::array<std::uint32_t, 4> errors{glGetError(), 0, 0, 0};
	bind_texture(id);

	if (transfer.configure) {
		glTexParameteri(type(), GL_TEXTURE_MIN_FILTER, transfer.min_filter);
		glTexParameteri(type(), GL_TEXTURE_MAG_FILTER, transfer.mag_filter);
		if (transfer.set_max_level) glTexParameteri(type(), GL_TEXTURE_MAX_LEVEL, levels);
		errors[1] = glGetError();
		if (transfer.anisotropy) {
			glTexParameterf(type(), GL_TEXTURE_MAX_ANISOTROPY_EXT, transfer.anisotropy);
			errors[2] = glGetError();
		}
	}

	// Load the data into texture
	glPixelStorei(GL_UNPACK_SWAP_BYTES, transfer.swap);
	auto data = bitmap.pixels.empty() ? nullptr : bitmap.pixels.data();
	if (transfer.reuse)
		glTexSubImage2D(type(), 0, 0, 0, bitmap.width, bitmap.height, transfer.channels, transfer.element, data);
	else
		glTexImage2D(type(), 0, transfer.internal_format, bitmap.width, bitmap.height, 0, transfer.channels, transfer.element, data);
	if (levels) glGenerateMipmap(type());
	errors[3] = glGetError();
	return errors;
}

std::array<std::uint32_t, 2> GLTextures::ensure_levels(std::uint32_t id, std::uint8_t levels) const noexcept {
	auto entry = glGetError();
	bind_texture(id);
	glTexParameteri(type(), GL_TEXTURE_MAX_LEVEL, levels);
	glGenerateMipmap(type());
	return {entry, glGetError()};
}

textures::WrapErrors GLTextures::draw_glyph(std::uint32_t id, std::int32_t first, textures::Wrap mode, bool changed) const noexcept {
	bind_texture(id);
	auto errors = setWrap(mode, changed);
	glDrawArrays(GL_TRIANGLE_STRIP, first, 4);
	return errors;
}

textures::WrapErrors GLTextures::setWrap(textures::Wrap mode, bool changed) noexcept {
	textures::WrapErrors errors{glGetError(), 0};
	if (changed) {
		glTexParameteri(type(), GL_TEXTURE_WRAP_S, static_cast<GLint>(mode));
		glTexParameteri(type(), GL_TEXTURE_WRAP_T, static_cast<GLint>(mode));
		errors.wrap = glGetError();
	}
	return errors;
}
