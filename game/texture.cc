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

void GLTextures::define_image(textures::Raster const& bitmap, textures::Transfer const& transfer) const noexcept {
	auto data = bitmap.pixels.empty() ? nullptr : bitmap.pixels.data();
	glTexImage2D(type(), 0, transfer.internal_format, bitmap.width, bitmap.height, 0, transfer.channels, transfer.element, data);
}

void GLTextures::update_image(textures::Raster const& bitmap, textures::Transfer const& transfer) const noexcept {
	glTexSubImage2D(type(), 0, 0, 0, bitmap.width, bitmap.height, transfer.channels, transfer.element, bitmap.pixels.data());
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
