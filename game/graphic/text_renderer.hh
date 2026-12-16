#pragma once

#include "performous-core/src/graph.rs.h"

struct TextRenderer final: notegraph::Painter {
	encoding::Codecs const& codecs() const noexcept override;
	std::unique_ptr<textures::DeviceTexture> allocate_texture() const override;
	std::uint32_t draw_error() const noexcept override;
	void depth_test(bool, bool) const noexcept override;
	shaders::Binding& shader_state(Window&) const noexcept override;
	std::array<std::uint32_t, 2> use_program(std::uint32_t, bool) const noexcept override;
	void blend_func(textures::BlendState const&) const noexcept override;
	std::array<std::uint32_t, 3> draw_arrays(std::uint32_t, rust::Slice<textures::Vertex const>) const noexcept override;
	void draw_ranges(rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const noexcept override;
	void upload_vertices(rust::Slice<textures::Vertex const>) const noexcept override;
	void draw_sprite(Window const&, notegraph::SpriteDraw const&) const noexcept override;
	display::Transforms& layers(Window&) const noexcept override;
	void sync_layers(Window&, bool colorOnly) const noexcept override;
	rust::String translate(rust::Str) const override;
	void lyric_colors(Window&, display::LyricColors const&) const noexcept override;
	std::unique_ptr<notegraph::TextLayout> text_layout(notegraph::Font const&, rust::Str) const override;
};
