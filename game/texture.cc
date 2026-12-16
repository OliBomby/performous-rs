#include "texture.hh"

#include "performous-core/src/display.rs.h"
#include "texturedecode.hh"

#include <stdexcept>

// The desktop has no additional image decoders. The queue tests link a
// synthetic decoder here so their jobs never depend on an installed theme.
bool textures::decode_other(Bytes, Raster&) { return false; }

std::shared_ptr<Texture> Texture::open(rust::Slice<std::uint8_t const> file) {
	auto image = std::make_shared<Texture>();
	image->m_load = textures::request(file, image);
	return image;
}

static_assert(GL_EXT_framebuffer_sRGB && GL_SRGB_ALPHA == 0x8c42 && GL_RGBA == 0x1908);
static_assert(static_cast<GLint>(textures::Wrap::Clamp) == GL_CLAMP_TO_EDGE);
static_assert(static_cast<GLint>(textures::Wrap::Repeat) == GL_REPEAT);

void Texture::load(textures::Raster const& bitmap, bool isText, std::uint8_t levels) {
	glutil::GLErrorChecker glerror("Texture::load");
	auto transfer = storage.transfer(bitmap, isText, levels);

	glActiveTexture(GL_TEXTURE0);
	glBindTexture(type(), id());

	if (transfer.configure) {
		glTexParameteri(type(), GL_TEXTURE_MIN_FILTER, transfer.min_filter);
		glTexParameteri(type(), GL_TEXTURE_MAG_FILTER, transfer.mag_filter);
		if (transfer.set_max_level) glTexParameteri(type(), GL_TEXTURE_MAX_LEVEL, storage.levels);
		glerror.check("glTexParameteri");
		if (epoxy_has_gl_extension("GL_EXT_texture_filter_anisotropic")) {
			glTexParameterf(type(), GL_TEXTURE_MAX_ANISOTROPY_EXT, 16.0f);
			glerror.check("MAX_ANISOTROPY_EXT");
		}
	}

	// Load the data into texture
	glPixelStorei(GL_UNPACK_SWAP_BYTES, transfer.swap);
	auto data = bitmap.pixels.empty() ? nullptr : bitmap.pixels.data();
	if (transfer.reuse)
		glTexSubImage2D(type(), 0, 0, 0, bitmap.width, bitmap.height, transfer.channels, transfer.element, data);
	else
		glTexImage2D(type(), 0, transfer.internal_format, bitmap.width, bitmap.height, 0, transfer.channels, transfer.element, data);
	if (storage.levels) glGenerateMipmap(type());
}

void Texture::ensureLevels(std::uint8_t levels) {
	storage.levels = levels;
	glutil::GLErrorChecker glerror("Texture::ensureLevels");
	glActiveTexture(GL_TEXTURE0);
	glBindTexture(type(), id());
	glTexParameteri(type(), GL_TEXTURE_MAX_LEVEL, storage.levels);
	glGenerateMipmap(type());
}
