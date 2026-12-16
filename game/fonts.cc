#include "texthost.hh"

#include <fontconfig/fontconfig.h>
#include <pango/pangocairo.h>

namespace notegraph {
	FontConfig::FontConfig(): handle(FcInitLoadConfig(), &FcConfigDestroy) {}

	std::unique_ptr<FontConfig> font_config() {
		auto db = std::make_unique<FontConfig>();
		if (!db->handle) return {};
		return db;
	}
	bool FontConfig::add_font(rust::Slice<std::uint8_t const> file) noexcept {
		return !file.empty() && file[file.size() - 1] == 0 &&
		       FcConfigAppFontAddFile(handle.get(), file.data()) == FcTrue;
	}
	bool FontConfig::build_fonts() noexcept { return FcConfigBuildFonts(handle.get()); }
	void FontConfig::use_fonts() const noexcept { FcConfigSetCurrent(handle.get()); }
	rust::String font_map(bool& freetype) {
		auto* map = pango_cairo_font_map_get_default();
		freetype = pango_cairo_font_map_get_font_type(PANGO_CAIRO_FONT_MAP(map)) == CAIRO_FONT_TYPE_FT;
		return G_OBJECT_TYPE_NAME(map);
	}
	rust::String switch_to_freetype() {
		auto map = pango_cairo_font_map_new_for_font_type(CAIRO_FONT_TYPE_FT);
		if (!map) return {};
		pango_cairo_font_map_set_default(PANGO_CAIRO_FONT_MAP(map));
		g_object_unref(map); // The thread's default map retains a reference.
		return G_OBJECT_TYPE_NAME(pango_cairo_font_map_get_default());
	}
}
