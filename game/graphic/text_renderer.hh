#pragma once

#include "performous-core/src/graph.rs.h"

struct TextRenderer final: notegraph::Painter {
	encoding::Codecs const& codecs() const noexcept override;
	textures::TextureDriver const& texture_driver() const noexcept override;
	std::uint32_t draw_error() const noexcept override;
	void depth_test(bool, bool) const noexcept override;
	std::array<std::uint32_t, 2> use_program(std::uint32_t, bool) const noexcept override;
	void blend_func(textures::BlendState const&) const noexcept override;
	std::array<std::uint32_t, 3> draw_arrays(std::uint32_t, rust::Slice<textures::Vertex const>) const noexcept override;
	void draw_ranges(rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const noexcept override;
	void upload_vertices(rust::Slice<textures::Vertex const>) const noexcept override;
	void draw_sprite(std::size_t, notegraph::SpriteDraw const&) const noexcept override;
	rust::String translate(rust::Str) const override;
	void upload_color(std::size_t, display::Matrix const&) const noexcept override;
	void upload_matrices(display::Matrices const&) const noexcept override;
	void lyric_colors(std::size_t, display::LyricColors const&) const noexcept override;
	std::unique_ptr<notegraph::TextLayout> text_layout(notegraph::Font const&, rust::Slice<std::uint8_t const>) const override;
};
