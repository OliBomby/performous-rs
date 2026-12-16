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
	struct FontConfig {
		std::unique_ptr<_FcConfig, void(*)(_FcConfig*)> handle;
#ifdef PERFORMOUS_CORE_ONLY
		bool add_font(rust::Slice<std::uint8_t const>) noexcept { return false; }
		bool build_fonts() noexcept { return false; }
		void use_fonts() const noexcept {}
#else
		FontConfig();
		bool add_font(rust::Slice<std::uint8_t const>) noexcept;
		bool build_fonts() noexcept;
		void use_fonts() const noexcept;
#endif
	};
#ifdef PERFORMOUS_CORE_ONLY
	// Standalone Cargo tests have no desktop font map.
	inline std::unique_ptr<FontConfig> font_config() { return {}; }
	inline rust::String font_map(bool&) { return {}; }
	inline rust::String switch_to_freetype() { return {}; }
#else
	std::unique_ptr<FontConfig> font_config();
	rust::String font_map(bool& freetype);
	rust::String switch_to_freetype();
#endif

	struct TextSize;
	struct Ink;
	struct Font;

	struct GlyphCanvas {
		virtual ~GlyphCanvas() = default;
		virtual void path(float inset) noexcept = 0;
		virtual void fill(std::array<float, 4> const&) noexcept = 0;
		virtual void stroke(Ink const&) noexcept = 0;
	};

	struct TextLayout {
		virtual ~TextLayout() = default;
		virtual void paint(Ink const&, textures::Raster&) = 0;
		virtual void clear_tabs() noexcept = 0;
		virtual TextSize extents(rust::Slice<std::uint8_t const>) = 0;
		virtual void tabs(rust::Slice<std::int32_t const>) = 0;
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
