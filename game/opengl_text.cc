#include "opengl_text.hh"

#include "configuration.hh"
#include "i18n.hh"
#include "unicode.hh"
#include "graphic/text_renderer.hh"
#include "performous-core/src/graph.rs.h"
#include "performous-core/src/dance.rs.h"

#include <array>
#include <cstdint>
#include <cmath>
#include <limits>
#include <string_view>

encoding::Codecs const& TextRenderer::codecs() const noexcept { return UnicodeUtil::codecs(); }

std::shared_ptr<Texture> TextRenderer::blank_texture() const { return std::make_shared<Texture>(); }

textures::Storage TextRenderer::storage(Texture const& image) const noexcept { return image.storage; }
std::shared_ptr<Texture> TextRenderer::open_image(rust::Slice<std::uint8_t const> file) const {
	return Texture::open(file);
}
void TextRenderer::upload_image(std::shared_ptr<Texture> const& image, textures::Raster const& frame, bool premultiplied, std::uint8_t levels) const {
	image->load(frame, premultiplied, levels);
}
void TextRenderer::ensure_levels(std::shared_ptr<Texture> const& image, std::uint8_t levels) const {
	image->ensureLevels(levels);
}
settings::Registry const& TextRenderer::settings() const noexcept { return *config.live; }
void TextRenderer::set_area(std::shared_ptr<Texture> const& image, textures::Layout const& area) const {
	if (!image) throw std::logic_error("Missing image");
	image->storage.area = area;
}
namespace {
	void drawTriangles(rust::Slice<textures::Vertex const> vertices) {
		if (vertices.size() > std::numeric_limits<GLsizei>::max()) throw std::out_of_range("Triangle count outside vertex buffer");
		glutil::drawVertices(GL_TRIANGLES, vertices.data(), static_cast<GLsizei>(vertices.size()));
	}
}
void TextRenderer::fill_background(Window& window, textures::Quad const& quad) const {
	bindShader(*window.binding(), window.programs().texture);
	glutil::drawVertices(GL_TRIANGLE_STRIP, quad.vertices.data(), 4);
}
std::uint32_t TextRenderer::draw_error() const noexcept { return glGetError(); }
void TextRenderer::depth_test(bool enabled, bool clear) const noexcept {
	if (clear) glClear(GL_DEPTH_BUFFER_BIT);
	if (enabled) glEnable(GL_DEPTH_TEST);
	else glDisable(GL_DEPTH_TEST);
}
shaders::Change TextRenderer::bind_image(Window& window, Texture const& texture) const {
	glutil::GLErrorChecker glerror(display::Marker::Texture);
	texture.bind();
	return bindShader(*window.binding(), window.programs().texture);
}
void TextRenderer::restore_program(Window& window, shaders::Change const& change) const noexcept {
	restoreShader(*window.binding(), change);
}
void TextRenderer::bound_strip(rust::Slice<textures::Vertex const> vertices) const {
	if (vertices.size() > std::numeric_limits<GLsizei>::max()) throw std::out_of_range("Invalid strip length");
	glutil::drawVertices(GL_TRIANGLE_STRIP, vertices.data(), static_cast<GLsizei>(vertices.size()));
}
void TextRenderer::solid_strip(Window& window, rust::Slice<textures::Vertex const> vertices) const {
	UseShader shader(window.binding(), window.programs().color);
	bound_strip(vertices);
}
void TextRenderer::object(Window& window, rust::Slice<textures::Vertex const> vertices) const {
	UseShader shader(window.binding(), window.programs().object);
	drawTriangles(vertices);
}
void TextRenderer::solid_triangles(Window& window, rust::Slice<textures::Vertex const> vertices) const {
	UseShader shader(window.binding(), window.programs().color);
	drawTriangles(vertices);
}
void TextRenderer::triangles(Window& window, Texture const& texture, rust::Slice<textures::Vertex const> vertices) const {
	UseTexture bind(window, texture);
	drawTriangles(vertices);
}
static_assert(GL_SRC_ALPHA == 0x0302 && GL_ONE == 1 && GL_ONE_MINUS_SRC_ALPHA == 0x0303);
void TextRenderer::glyph_quads(Window& window, rust::Slice<notegraph::GlyphImage const> images,
        rust::Slice<textures::Vertex const> vertices) const {
	if (images.size() > std::numeric_limits<GLint>::max() / 4 || vertices.size() != images.size() * 4)
		throw std::out_of_range("Invalid glyph vertex count");
	UseShader shader(window.binding(), window.programs().texture);
	glutil::DirectCheck upload("VertexArray::draw");
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
	upload.check("draw arrays");
	for (std::size_t i = 0; i < images.size(); ++i) {
		auto const& image = images[i].texture;
		if (!image || image->storage.blend == textures::Blend::Empty) continue;
		window.blend(image->storage.blend);
		glutil::GLErrorChecker glerror(display::Marker::Quad);
		image->bind();
		image->setWrap(textures::Wrap::Clamp, glerror);
		glDrawArrays(GL_TRIANGLE_STRIP, static_cast<GLint>(4 * i), 4);
	}
}

void TextRenderer::blended_quad(Window& window, Texture const& image, textures::Quad const& quad) const {
	if (image.storage.blend == textures::Blend::Empty) return;
	window.blend(image.storage.blend);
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
	glutil::DirectCheck glerror("VertexArray::draw");
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
	glerror.check("draw arrays");
	glMultiDrawArrays(GL_TRIANGLE_STRIP, first.data(), counts.data(), static_cast<GLsizei>(counts.size()));
}
void TextRenderer::sprites(Window& window, Texture const& texture, rust::Slice<dance::SpriteDraw const> draws,
		rust::Slice<textures::Vertex const> vertices) const {
	if (draws.empty()) return;
	UseTexture bind(window, window.programs().dance, texture);
	glutil::DirectCheck glerror("VertexArray::draw");
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
	glerror.check("draw arrays");
	for (auto const& draw: draws) {
		glBufferSubData(GL_UNIFORM_BUFFER, window.programs().blocks.dance, sizeof(draw.block), &draw.block);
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
