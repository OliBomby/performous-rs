#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <memory>

struct _FcConfig;
namespace encoding { struct Codecs; }
namespace textures { struct TextureDriver; struct BlendState; struct Raster; struct Vertex; }
namespace display { struct LyricColors; struct Matrix; struct Matrices; }

namespace notegraph {
	struct SpriteDraw;
	using FontConfig = _FcConfig;
#ifdef PERFORMOUS_CORE_ONLY
	// Standalone Cargo tests have no desktop font map. MinGW resolves
	// every symbol in the drawing bridge, even for unused entry points.
	inline std::shared_ptr<FontConfig> font_config() { return {}; }
	inline bool add_font(std::shared_ptr<FontConfig> const&, rust::Slice<std::uint8_t const>) noexcept { return false; }
	inline bool build_fonts(std::shared_ptr<FontConfig> const&) noexcept { return false; }
	inline void use_fonts(std::shared_ptr<FontConfig> const&) noexcept {}
	inline rust::String font_map() { return {}; }
	inline bool uses_freetype() noexcept { return false; }
	inline rust::String switch_to_freetype() { return {}; }
#else
	std::shared_ptr<FontConfig> font_config();
	bool add_font(std::shared_ptr<FontConfig> const&, rust::Slice<std::uint8_t const>) noexcept;
	bool build_fonts(std::shared_ptr<FontConfig> const&) noexcept;
	void use_fonts(std::shared_ptr<FontConfig> const&) noexcept;
	rust::String font_map();
	bool uses_freetype() noexcept;
	rust::String switch_to_freetype();
#endif

	struct TextSize;
	struct Ink;
	struct Font;
	struct TabStops;

	struct TextLayout {
		virtual ~TextLayout() = default;
		virtual void paint(Ink const&, textures::Raster&) = 0;
		virtual void clear_tabs() noexcept = 0;
		virtual TextSize extents(rust::Slice<std::uint8_t const>) = 0;
		virtual void tabs(TabStops const&) = 0;
	};

	struct Painter {
		virtual ~Painter() = default;
		virtual encoding::Codecs const& codecs() const noexcept = 0;
		virtual textures::TextureDriver const& texture_driver() const noexcept = 0;
		virtual std::uint32_t draw_error() const noexcept = 0;
		virtual void depth_test(bool, bool) const noexcept = 0;
		virtual std::array<std::uint32_t, 2> use_program(std::uint32_t, bool) const noexcept = 0;
		virtual void blend_func(textures::BlendState const&) const noexcept = 0;
		virtual std::array<std::uint32_t, 3> draw_arrays(std::uint32_t, rust::Slice<textures::Vertex const>) const noexcept = 0;
		virtual void draw_ranges(rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const noexcept = 0;
		virtual void upload_vertices(rust::Slice<textures::Vertex const>) const noexcept = 0;
		virtual void draw_sprite(std::size_t, notegraph::SpriteDraw const&) const noexcept = 0;
		virtual rust::String translate(rust::Str) const = 0;
		virtual void upload_color(std::size_t, display::Matrix const&) const noexcept = 0;
		virtual void upload_matrices(display::Matrices const&) const noexcept = 0;
		virtual void lyric_colors(std::size_t, display::LyricColors const&) const noexcept = 0;
		virtual std::unique_ptr<TextLayout> text_layout(Font const&, rust::Slice<std::uint8_t const>) const = 0;
	};
}
