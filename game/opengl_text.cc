#include "opengl_text.hh"

#include "configuration.hh"
#include "i18n.hh"
#include "unicode.hh"
#include "graphic/text_renderer.hh"
#include "fontconfig/fontconfig.h"
#include "performous-core/src/graph.rs.h"
#include "performous-core/src/dance.rs.h"
#include "util.hh"

#include <array>
#include <cstdint>
#include <cmath>
#include <limits>
#include <string_view>

void loadFonts() {
	auto fonts = std::unique_ptr<FcConfig, decltype(&FcConfigDestroy)>(FcInitLoadConfig(), &FcConfigDestroy);
	if (!fonts) throw std::runtime_error("Could not build font database.");
	notegraph::load_fonts(*fonts, *config.live);
}

encoding::Codecs const& TextRenderer::codecs() const noexcept { return UnicodeUtil::codecs(); }

std::shared_ptr<Texture> TextRenderer::blank_texture() const { return std::make_shared<Texture>(); }

textures::Layout TextRenderer::area(Texture const& image) const noexcept { return image.dimensions; }
std::shared_ptr<Texture> TextRenderer::open_image(rust::Slice<std::uint8_t const> file) const {
	return Texture::open(file);
}
void TextRenderer::upload_image(std::shared_ptr<Texture> const& image, textures::Raster const& frame, std::uint8_t levels) const {
	image->load(frame, false, levels);
}
void TextRenderer::ensure_levels(std::shared_ptr<Texture> const& image, std::uint8_t levels) const {
	image->ensureLevels(levels);
}
settings::Registry const& TextRenderer::settings() const noexcept { return *config.live; }
float TextRenderer::pixel_width(Texture const& image) const noexcept { return image.width(); }
bool TextRenderer::empty_image(Texture const& image) const noexcept { return image.empty(); }
void TextRenderer::set_area(std::shared_ptr<Texture> const& image, textures::Layout const& area) const {
	if (!image) throw std::logic_error("Missing image");
	image->dimensions = area;
}
namespace {
	void drawTriangles(rust::Slice<textures::Vertex const> vertices) {
		if (vertices.size() > std::numeric_limits<GLsizei>::max()) throw std::out_of_range("Triangle count outside vertex buffer");
		glutil::drawVertices(GL_TRIANGLES, vertices.data(), static_cast<GLsizei>(vertices.size()));
	}
}
void TextRenderer::fill_background(Window& window, textures::Quad const& quad) const {
	bindShader(window.programs().texture);
	glutil::drawVertices(GL_TRIANGLE_STRIP, quad.vertices.data(), 4);
}
void TextRenderer::solid_triangles(Window& window, rust::Slice<textures::Vertex const> vertices) const {
	UseShader shader(window.programs().color);
	drawTriangles(vertices);
}
void TextRenderer::triangles(Window& window, Texture const& texture, rust::Slice<textures::Vertex const> vertices) const {
	UseTexture bind(window, texture);
	drawTriangles(vertices);
}
void TextRenderer::blended_quad(Window& window, Texture const& image, textures::Quad const& quad) const {
	if (image.empty()) return;
	glBlendFunc(image.premultiplied() ? GL_ONE : GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
	image.drawQuad(window, quad);
}
void TextRenderer::paint_quad(Window& window, Texture const& image, textures::Quad const& quad) const {
	image.drawQuad(window, quad);
}

void TextRenderer::strips(Window& window, Texture const& image, rust::Slice<textures::Vertex const> vertices,
		rust::Slice<std::int32_t const> first, rust::Slice<std::int32_t const> counts) const {
	UseTexture bind(window, image);
	if (first.size() != counts.size() || first.size() > std::numeric_limits<GLsizei>::max())
		throw std::out_of_range("Invalid triangle strip count");
	if (first.empty()) return;
	if (first.size() == 1 && first[0] == 0 && static_cast<std::size_t>(counts[0]) == vertices.size()) {
		glutil::drawVertices(GL_TRIANGLE_STRIP, vertices.data(), counts[0]);
		return;
	}
	glutil::GLErrorChecker glerror("VertexArray::draw");
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
	glerror.check("draw arrays");
	glMultiDrawArrays(GL_TRIANGLE_STRIP, first.data(), counts.data(), static_cast<GLsizei>(counts.size()));
}
void TextRenderer::sprites(Window& window, Texture const& texture, rust::Slice<dance::SpriteDraw const> draws,
		rust::Slice<textures::Vertex const> vertices) const {
	if (draws.empty()) return;
	UseTexture bind(window.programs().dance, texture);
	glutil::GLErrorChecker glerror("VertexArray::draw");
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
	glerror.check("draw arrays");
	for (auto const& draw: draws) {
		glBufferSubData(GL_UNIFORM_BUFFER, glutil::uniforms().dance, sizeof(draw.block), &draw.block);
		if (draw.counts[1]) glMultiDrawArrays(GL_TRIANGLE_STRIP, draw.first.data(), draw.counts.data(), 2);
		else glDrawArrays(GL_TRIANGLE_STRIP, draw.first[0], draw.counts[0]);
	}
}

display::Transforms& TextRenderer::layers(Window& window) const noexcept { return window.m_transforms; }
void TextRenderer::sync_layers(Window& window, bool colorOnly) const noexcept {
	if (colorOnly) window.updateColor();
	else window.updateTransforms();
}
rust::String TextRenderer::translate(rust::Str key) const { return _(std::string(key)); }
