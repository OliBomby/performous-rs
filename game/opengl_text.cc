#include "opengl_text.hh"

#include "i18n.hh"
#include "unicode.hh"
#include "graphic/text_renderer.hh"
#include "performous-core/src/graph.rs.h"

#include <algorithm>
#include <cstdint>

encoding::Codecs const& TextRenderer::codecs() const noexcept { return UnicodeUtil::codecs(); }

textures::TextureDriver const& TextRenderer::texture_driver() const noexcept {
	static GLTextures const driver;
	return driver;
}

std::uint32_t TextRenderer::draw_error() const noexcept { return glGetError(); }
void TextRenderer::depth_test(bool enabled, bool clear) const noexcept {
	if (clear) glClear(GL_DEPTH_BUFFER_BIT);
	if (enabled) glEnable(GL_DEPTH_TEST);
	else glDisable(GL_DEPTH_TEST);
}
std::array<std::uint32_t, 2> TextRenderer::use_program(std::uint32_t program, bool restoring) const noexcept {
	auto entry = restoring ? 0u : glGetError();
	glUseProgram(program);
	return {entry, restoring ? 0u : glGetError()};
}
void TextRenderer::blend_func(textures::BlendState const& factors) const noexcept {
	glBlendFunc(factors.source, factors.destination);
}
static_assert(GL_TRIANGLES == 0x0004 && GL_TRIANGLE_STRIP == 0x0005);
// A complete strip or triangle list needs a single trip to the driver.
std::array<std::uint32_t, 3> TextRenderer::draw_arrays(std::uint32_t mode, rust::Slice<textures::Vertex const> vertices) const noexcept {
	auto entry = glGetError();
	std::uint32_t uploaded = 0;
	if (!vertices.empty()) {
		upload_vertices(vertices);
		uploaded = glGetError();
		glDrawArrays(mode, 0, static_cast<GLsizei>(vertices.size()));
	}
	return {entry, uploaded, glGetError()};
}
void TextRenderer::upload_vertices(rust::Slice<textures::Vertex const> vertices) const noexcept {
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
}

void TextRenderer::draw_ranges(rust::Slice<std::int32_t const> first, rust::Slice<std::int32_t const> counts) const noexcept {
	auto size = std::min(first.size(), counts.size());
	glMultiDrawArrays(GL_TRIANGLE_STRIP, first.data(), counts.data(), static_cast<GLsizei>(size));
}

void TextRenderer::draw_sprite(std::size_t offset, notegraph::SpriteDraw const& draw) const noexcept {
	glBufferSubData(GL_UNIFORM_BUFFER, offset, sizeof(draw.block), &draw.block);
	if (draw.counts[1]) glMultiDrawArrays(GL_TRIANGLE_STRIP, draw.first.data(), draw.counts.data(), 2);
	else glDrawArrays(GL_TRIANGLE_STRIP, draw.first[0], draw.counts[0]);
}

void TextRenderer::upload_matrices(display::Matrices const& matrices) const noexcept {
	glBufferSubData(GL_UNIFORM_BUFFER, 0, sizeof(matrices), &matrices);
}
void TextRenderer::upload_color(std::size_t offset, display::Matrix const& color) const noexcept {
	glBufferSubData(GL_UNIFORM_BUFFER, offset, sizeof(color), &color);
}
void TextRenderer::lyric_colors(std::size_t offset, display::LyricColors const& colors) const noexcept {
	glBufferSubData(GL_UNIFORM_BUFFER, offset, sizeof(colors), &colors);
}
rust::String TextRenderer::translate(rust::Str key) const { return _(std::string(key)); }
