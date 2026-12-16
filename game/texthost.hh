#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>

struct _FcConfig;
class Window;
class Texture;
namespace shaders { struct Change; }
namespace encoding { struct Codecs; }
namespace dance { struct SpriteDraw; }
namespace settings { struct Registry; }
namespace textures { struct ImageTarget; struct Raster; struct Storage; struct Layout; struct Quad; struct Vertex; }
namespace display { struct LyricColors; struct Transforms; }

namespace notegraph {
	struct GlyphImage;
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
		virtual std::shared_ptr<Texture> blank_texture() const = 0;
		virtual textures::Storage storage(Texture const&) const noexcept = 0;
		virtual std::shared_ptr<textures::ImageTarget> upload_target(std::shared_ptr<Texture> const&) const noexcept = 0;
		virtual void upload_image(std::shared_ptr<Texture> const&, textures::Raster const&, bool premultiplied, std::uint8_t) const = 0;
		virtual void ensure_levels(std::shared_ptr<Texture> const&, std::uint8_t) const = 0;
		virtual settings::Registry const& settings() const noexcept = 0;
		virtual void set_area(std::shared_ptr<Texture> const&, textures::Layout const&) const = 0;
		virtual void fill_background(Window&, textures::Quad const&) const = 0;
		virtual std::uint32_t draw_error() const noexcept = 0;
		virtual void depth_test(bool, bool) const noexcept = 0;
		virtual shaders::Change bind_image(Window&, Texture const&) const = 0;
		virtual void restore_program(Window&, shaders::Change const&) const noexcept = 0;
		virtual void bound_strip(rust::Slice<textures::Vertex const>) const = 0;
		virtual void solid_strip(Window&, rust::Slice<textures::Vertex const>) const = 0;
		virtual void object(Window&, rust::Slice<textures::Vertex const>) const = 0;
		virtual void solid_triangles(Window&, rust::Slice<textures::Vertex const>) const = 0;
		virtual void triangles(Window&, Texture const&, rust::Slice<textures::Vertex const>) const = 0;
		virtual void glyph_quads(Window&, rust::Slice<GlyphImage const>, rust::Slice<textures::Vertex const>) const = 0;
		virtual void blended_quad(Window&, Texture const&, textures::Quad const&) const = 0;
		virtual void paint_quad(Window&, Texture const&, textures::Quad const&) const = 0;
		virtual void strips(Window&, Texture const&, rust::Slice<textures::Vertex const>, rust::Slice<std::int32_t const>, rust::Slice<std::int32_t const>) const = 0;
		virtual void sprites(Window&, Texture const&, rust::Slice<dance::SpriteDraw const>, rust::Slice<textures::Vertex const>) const = 0;
		virtual display::Transforms& layers(Window&) const noexcept = 0;
		virtual void sync_layers(Window&, bool colorOnly) const noexcept = 0;
		virtual rust::String translate(rust::Str) const = 0;
		virtual void lyric_colors(Window&, display::LyricColors const&) const noexcept = 0;
		virtual std::unique_ptr<TextLayout> text_layout(Font const&, rust::Str) const = 0;
	};
}
