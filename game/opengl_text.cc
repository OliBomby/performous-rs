#include "opengl_text.hh"

#include "i18n.hh"
#include "unicode.hh"
#include "graphic/text_renderer.hh"
#include "performous-core/src/graph.rs.h"

#include <algorithm>
#include <cstdint>

encoding::Codecs const& TextRenderer::codecs() const noexcept { return UnicodeUtil::codecs(); }

std::unique_ptr<textures::DeviceTexture> TextRenderer::allocate_texture() const { return std::make_unique<Texture>(); }

std::uint32_t TextRenderer::draw_error() const noexcept { return glGetError(); }
void TextRenderer::depth_test(bool enabled, bool clear) const noexcept {
	if (clear) glClear(GL_DEPTH_BUFFER_BIT);
	if (enabled) glEnable(GL_DEPTH_TEST);
	else glDisable(GL_DEPTH_TEST);
}
shaders::Binding& TextRenderer::shader_state(Window& window) const noexcept {
	return window.binding();
}
void TextRenderer::use_program(std::uint32_t program, bool restoring) const noexcept {
	if (restoring) glUseProgram(program);
	else useProgram(program);
}
void TextRenderer::blend_func(textures::BlendState const& factors) const noexcept {
	glBlendFunc(factors.source, factors.destination);
}
static_assert(GL_TRIANGLES == 0x0004 && GL_TRIANGLE_STRIP == 0x0005);
// A complete strip or triangle list needs a single trip to the driver.
void TextRenderer::draw_arrays(std::uint32_t mode, rust::Slice<textures::Vertex const> vertices) const noexcept {
	glutil::DirectCheck check("VertexArray::draw");
	if (vertices.empty()) return;
	upload_vertices(vertices);
	check.check("draw arrays");
	glDrawArrays(mode, 0, static_cast<GLsizei>(vertices.size()));
}
static_assert(GL_SRC_ALPHA == 0x0302 && GL_ONE == 1 && GL_ONE_MINUS_SRC_ALPHA == 0x0303);
void TextRenderer::upload_vertices(rust::Slice<textures::Vertex const> vertices) const noexcept {
	glBufferData(GL_ARRAY_BUFFER, static_cast<GLsizeiptr>(vertices.size() * sizeof(textures::Vertex)),
	             vertices.data(), GL_DYNAMIC_DRAW);
}

void TextRenderer::draw_ranges(rust::Slice<std::int32_t const> first, rust::Slice<std::int32_t const> counts) const noexcept {
	auto size = std::min(first.size(), counts.size());
	glMultiDrawArrays(GL_TRIANGLE_STRIP, first.data(), counts.data(), static_cast<GLsizei>(size));
}

void TextRenderer::draw_sprite(Window const& window, notegraph::SpriteDraw const& draw) const noexcept {
	glBufferSubData(GL_UNIFORM_BUFFER, window.programs().blocks.dance, sizeof(draw.block), &draw.block);
	if (draw.counts[1]) glMultiDrawArrays(GL_TRIANGLE_STRIP, draw.first.data(), draw.counts.data(), 2);
	else glDrawArrays(GL_TRIANGLE_STRIP, draw.first[0], draw.counts[0]);
}

display::Transforms& TextRenderer::layers(Window& window) const noexcept { return window.m_transforms; }
void TextRenderer::sync_layers(Window& window, bool colorOnly) const noexcept {
	if (colorOnly) window.updateColor();
	else window.updateTransforms();
}
rust::String TextRenderer::translate(rust::Str key) const { return _(std::string(key)); }
