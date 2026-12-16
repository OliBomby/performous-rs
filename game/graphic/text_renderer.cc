#include "text_renderer.hh"
#include "performous-core/src/graph.rs.h"
#include "rust/cxx.h"

#include <pango/pangocairo.h>
#include <cmath>
#include <limits>
#include <memory>
#include <stdexcept>
#include <string_view>

namespace {
	static_assert(CAIRO_LINE_JOIN_MITER == 0 && CAIRO_LINE_JOIN_ROUND == 1 && CAIRO_LINE_JOIN_BEVEL == 2);
	static_assert(CAIRO_LINE_CAP_BUTT == 0 && CAIRO_LINE_CAP_ROUND == 1 && CAIRO_LINE_CAP_SQUARE == 2);
	static_assert(PANGO_SCALE == 1024 && PANGO_WEIGHT_NORMAL == 400 && PANGO_WEIGHT_BOLD == 700 && PANGO_WEIGHT_ULTRABOLD == 800);
	static_assert(PANGO_ALIGN_LEFT == 0 && PANGO_ALIGN_CENTER == 1 && PANGO_ALIGN_RIGHT == 2);
	static_assert(PANGO_STYLE_NORMAL == 0 && PANGO_STYLE_OBLIQUE == 1 && PANGO_STYLE_ITALIC == 2);

	struct Canvas final: notegraph::GlyphCanvas {
		cairo_t* dc;
		PangoLayout* layout;

		Canvas(cairo_t* context, PangoLayout* text): dc(context), layout(text) {}
		void path(float inset) noexcept override {
			cairo_move_to(dc, inset, inset);
			pango_cairo_update_layout(dc, layout);
			pango_cairo_layout_path(dc, layout);
		}
		void fill(std::array<float, 4> const& color) noexcept override {
			cairo_set_source_rgba(dc, color[0], color[1], color[2], color[3]);
			cairo_fill_preserve(dc);
		}
		void stroke(notegraph::Ink const& ink) noexcept override {
			cairo_set_line_join(dc, static_cast<cairo_line_join_t>(ink.join));
			cairo_set_line_cap(dc, static_cast<cairo_line_cap_t>(ink.cap));
			cairo_set_miter_limit(dc, ink.miter_limit);
			cairo_set_line_width(dc, ink.border);
			cairo_set_source_rgba(dc, ink.stroke[0], ink.stroke[1], ink.stroke[2], ink.stroke[3]);
			cairo_stroke(dc);
		}
	};

	struct Layout final: notegraph::TextLayout {
		std::unique_ptr<PangoLayout, decltype(&g_object_unref)> layout{nullptr, g_object_unref};

		void paint(notegraph::Ink const&, textures::Raster&) override;
		Layout(notegraph::Font const& font, rust::Slice<std::uint8_t const> family) {
			std::unique_ptr<PangoFontDescription, decltype(&pango_font_description_free)>
				desc(pango_font_description_new(), pango_font_description_free);
			pango_font_description_set_weight(desc.get(), static_cast<PangoWeight>(font.weight));
			pango_font_description_set_style(desc.get(), static_cast<PangoStyle>(font.style));
			if (family.empty() || family[family.size() - 1] != 0)
				throw std::invalid_argument("Unterminated font family");
			pango_font_description_set_family(desc.get(), reinterpret_cast<char const*>(family.data()));
			pango_font_description_set_absolute_size(desc.get(), font.absolute_size);
			std::unique_ptr<PangoContext, decltype(&g_object_unref)>
				context(pango_font_map_create_context(pango_cairo_font_map_get_default()), g_object_unref);
			layout.reset(pango_layout_new(context.get()));
			pango_layout_set_alignment(layout.get(), static_cast<PangoAlignment>(font.alignment));
			pango_layout_set_font_description(layout.get(), desc.get());
		}

		notegraph::TextSize extents(rust::Slice<std::uint8_t const> bytes) override {
			std::string_view text(bytes.empty() ? "" : reinterpret_cast<char const*>(bytes.data()), bytes.size());
			if (text.size() > static_cast<std::size_t>(std::numeric_limits<int>::max()))
				throw std::length_error("Text exceeds the Pango layout limit");
			pango_layout_set_text(layout.get(), text.data(), static_cast<int>(text.size()));
			PangoRectangle rect;
			pango_layout_get_pixel_extents(layout.get(), nullptr, &rect);
			return {static_cast<float>(rect.width), static_cast<float>(rect.height)};
		}

		void clear_tabs() noexcept override { pango_layout_set_tabs(layout.get(), nullptr); }

		void tabs(rust::Slice<std::int32_t const> stops) override {
			std::unique_ptr<PangoTabArray, decltype(&pango_tab_array_free)>
				tabs(pango_tab_array_new(static_cast<int>(stops.size()), TRUE), pango_tab_array_free);
			for (std::size_t i = 0; i < stops.size(); ++i)
				pango_tab_array_set_tab(tabs.get(), static_cast<int>(i), PANGO_TAB_LEFT, stops[i]);
			pango_layout_set_tabs(layout.get(), tabs.get());
		}
	};
}

std::unique_ptr<notegraph::TextLayout> TextRenderer::text_layout(notegraph::Font const& font, rust::Slice<std::uint8_t const> family) const {
	return std::make_unique<Layout>(font, family);
}

void Layout::paint(notegraph::Ink const& ink, textures::Raster& bitmap) {
	std::unique_ptr<cairo_surface_t, decltype(&cairo_surface_destroy)> surface(
	  cairo_image_surface_create_for_data(bitmap.pixels.empty() ? nullptr : bitmap.pixels.data(), CAIRO_FORMAT_ARGB32,
	      static_cast<int>(bitmap.width), static_cast<int>(bitmap.height), static_cast<int>(bitmap.width * 4)),
	  cairo_surface_destroy);
	if (cairo_surface_status(surface.get()) != CAIRO_STATUS_SUCCESS)
		throw std::runtime_error(cairo_status_to_string(cairo_surface_status(surface.get())));
	std::unique_ptr<cairo_t, decltype(&cairo_destroy)> dc(cairo_create(surface.get()), cairo_destroy);
	// Keep things sharp and fast, we scale with OpenGL anyway...
	cairo_set_antialias(dc.get(), CAIRO_ANTIALIAS_FAST);
	// Rust lends us a cleared ARGB surface for this glyph run.
	cairo_set_operator(dc.get(),CAIRO_OPERATOR_SOURCE);
	Canvas canvas(dc.get(), layout.get());
	ink.draw(canvas);
	if (cairo_status(dc.get()) != CAIRO_STATUS_SUCCESS)
		throw std::runtime_error(cairo_status_to_string(cairo_status(dc.get())));
	cairo_surface_flush(surface.get());
}
