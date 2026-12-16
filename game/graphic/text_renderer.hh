#pragma once

#include "performous-core/src/graph.rs.h"

struct TextRenderer final: notegraph::Painter {
	encoding::Codecs const& codecs() const noexcept override;
	std::shared_ptr<Texture> blank_texture() const override;
	textures::Layout area(Texture const&) const noexcept override;
	std::shared_ptr<Texture> open_image(rust::Slice<std::uint8_t const>) const override;
	void upload_image(std::shared_ptr<Texture> const&, textures::Raster const&, std::uint8_t) const override;
	void ensure_levels(std::shared_ptr<Texture> const&, std::uint8_t) const override;
	settings::Registry const& settings() const noexcept override;
	float pixel_width(Texture const&) const noexcept override;
	bool empty_image(Texture const&) const noexcept override;
	void set_area(std::shared_ptr<Texture> const&, textures::Layout const&) const override;
	void fill_background(Window&, textures::Quad const&) const override;
	void solid_triangles(Window&, rust::Slice<textures::Vertex const>) const override;
	void triangles(Window&, Texture const&, rust::Slice<textures::Vertex const>) const override;
	void blended_quad(Window&, Texture const&, textures::Quad const&) const override;
	void paint_quad(Window&, Texture const&, textures::Quad const&) const override;
	void strips(Window&, Texture const&, rust::Slice<textures::Vertex const>, rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const override;
	void sprites(Window&, Texture const&, rust::Slice<dance::SpriteDraw const>, rust::Slice<textures::Vertex const>) const override;
	display::Transforms& layers(Window&) const noexcept override;
	void sync_layers(Window&, bool colorOnly) const noexcept override;
	rust::String translate(rust::Str) const override;
	void lyric_colors(Window&, display::LyricColors const&) const noexcept override;
	std::unique_ptr<notegraph::TextLayout> text_layout() const override;
	std::shared_ptr<Texture> upload_text(textures::Raster const&) const override;
};
