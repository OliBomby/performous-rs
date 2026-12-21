#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>

namespace textures { struct TextureDriver; struct BlendState; struct Vertex; }
namespace display { struct LyricColors; struct Matrix; struct Matrices; }

namespace notegraph {
	struct SpriteDraw;
	struct Painter {
		virtual ~Painter() = default;
		virtual textures::TextureDriver const& texture_driver() const noexcept = 0;
		virtual std::uint32_t draw_error() const noexcept = 0;
		virtual void depth_test(bool, bool) const noexcept = 0;
		virtual std::array<std::uint32_t, 2> use_program(std::uint32_t, bool) const noexcept = 0;
		virtual void blend_func(textures::BlendState const&) const noexcept = 0;
		virtual std::array<std::uint32_t, 3> draw_arrays(std::uint32_t, rust::Slice<textures::Vertex const>) const noexcept = 0;
		virtual void draw_ranges(rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const noexcept = 0;
		virtual void upload_vertices(rust::Slice<textures::Vertex const>) const noexcept = 0;
		virtual void draw_sprite(std::size_t, notegraph::SpriteDraw const&) const noexcept = 0;
		virtual void upload_color(std::size_t, display::Matrix const&) const noexcept = 0;
		virtual void upload_matrices(display::Matrices const&) const noexcept = 0;
		virtual void lyric_colors(std::size_t, display::LyricColors const&) const noexcept = 0;
	};
}

namespace desktop_sdl {
	notegraph::Painter const& painter();
}
