#pragma once

#include "performous-core/src/graph.rs.h"

struct TextRenderer final: notegraph::Painter {
	encoding::Codecs const& codecs() const noexcept override;
	std::shared_ptr<Texture> blank_texture() const override;
	textures::Storage storage(Texture const&) const noexcept override;
	std::shared_ptr<textures::ImageTarget> upload_target(std::shared_ptr<Texture> const&) const noexcept override;
	void upload_image(std::shared_ptr<Texture> const&, textures::Raster const&, bool premultiplied, std::uint8_t) const override;
	void ensure_levels(std::shared_ptr<Texture> const&, std::uint8_t) const override;
	settings::Registry const& settings() const noexcept override;
	void set_area(std::shared_ptr<Texture> const&, textures::Layout const&) const override;
	void fill_background(Window&, textures::Quad const&) const override;
	std::uint32_t draw_error() const noexcept override;
	void depth_test(bool, bool) const noexcept override;
	shaders::Change bind_image(Window&, Texture const&) const override;
	void restore_program(Window&, shaders::Change const&) const noexcept override;
	void bound_strip(rust::Slice<textures::Vertex const>) const override;
	void solid_strip(Window&, rust::Slice<textures::Vertex const>) const override;
	void object(Window&, rust::Slice<textures::Vertex const>) const override;
	void solid_triangles(Window&, rust::Slice<textures::Vertex const>) const override;
	void triangles(Window&, Texture const&, rust::Slice<textures::Vertex const>) const override;
	void glyph_quads(Window&, rust::Slice<notegraph::GlyphImage const>, rust::Slice<textures::Vertex const>) const override;
	void blended_quad(Window&, Texture const&, textures::Quad const&) const override;
	void paint_quad(Window&, Texture const&, textures::Quad const&) const override;
	void strips(Window&, Texture const&, rust::Slice<textures::Vertex const>, rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const override;
	void sprites(Window&, Texture const&, rust::Slice<notegraph::SpriteDraw const>, rust::Slice<textures::Vertex const>) const override;
	display::Transforms& layers(Window&) const noexcept override;
	void sync_layers(Window&, bool colorOnly) const noexcept override;
	rust::String translate(rust::Str) const override;
	void lyric_colors(Window&, display::LyricColors const&) const noexcept override;
	std::unique_ptr<notegraph::TextLayout> text_layout(notegraph::Font const&, rust::Str) const override;
};
