#pragma once

#include "rust/cxx.h"
#include <array>
#include <cstdint>
#include <memory>

struct _FcConfig;
class Window;
namespace shaders { struct Binding; }
namespace encoding { struct Codecs; }
namespace textures { struct DeviceTexture; struct BlendState; struct Raster; struct Vertex; }
namespace display { struct LyricColors; struct Transforms; }

namespace notegraph {
	struct SpriteDraw;
	using FontConfig = _FcConfig;
	std::shared_ptr<FontConfig> font_config();
	bool add_font(std::shared_ptr<FontConfig> const&, rust::Slice<std::uint8_t const>);
	bool build_fonts(std::shared_ptr<FontConfig> const&) noexcept;
	void use_fonts(std::shared_ptr<FontConfig> const&) noexcept;
	rust::String font_map();
	bool uses_freetype() noexcept;
	rust::String switch_to_freetype();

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
		virtual std::unique_ptr<textures::DeviceTexture> allocate_texture() const = 0;
		virtual std::uint32_t draw_error() const noexcept = 0;
		virtual void depth_test(bool, bool) const noexcept = 0;
		virtual shaders::Binding& shader_state(Window&) const noexcept = 0;
		virtual std::array<std::uint32_t, 2> use_program(std::uint32_t, bool) const noexcept = 0;
		virtual void blend_func(textures::BlendState const&) const noexcept = 0;
		virtual std::array<std::uint32_t, 3> draw_arrays(std::uint32_t, rust::Slice<textures::Vertex const>) const noexcept = 0;
		virtual void draw_ranges(rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const noexcept = 0;
		virtual void upload_vertices(rust::Slice<textures::Vertex const>) const noexcept = 0;
		virtual void draw_sprite(Window const&, notegraph::SpriteDraw const&) const noexcept = 0;
		virtual display::Transforms& layers(Window&) const noexcept = 0;
		virtual void sync_layers(Window&, bool colorOnly) const noexcept = 0;
		virtual rust::String translate(rust::Str) const = 0;
		virtual void lyric_colors(Window&, display::LyricColors const&) const noexcept = 0;
		virtual std::unique_ptr<TextLayout> text_layout(Font const&, rust::Str) const = 0;
	};
}
