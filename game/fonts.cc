#include "texthost.hh"

#include <fontconfig/fontconfig.h>
#include <pango/pangocairo.h>

namespace notegraph {
	std::shared_ptr<FontConfig> font_config() {
		auto db = FcInitLoadConfig();
		if (!db) return {};
		return {db, &FcConfigDestroy};
	}
	bool add_font(std::shared_ptr<FontConfig> const& db, rust::Slice<std::uint8_t const> file) noexcept {
		return db && !file.empty() && file[file.size() - 1] == 0 &&
		       FcConfigAppFontAddFile(db.get(), file.data()) == FcTrue;
	}
	bool build_fonts(std::shared_ptr<FontConfig> const& db) noexcept { return FcConfigBuildFonts(db.get()); }
	void use_fonts(std::shared_ptr<FontConfig> const& db) noexcept { FcConfigSetCurrent(db.get()); }
	rust::String font_map() { return G_OBJECT_TYPE_NAME(pango_cairo_font_map_get_default()); }
	bool uses_freetype() noexcept {
		return pango_cairo_font_map_get_font_type(PANGO_CAIRO_FONT_MAP(pango_cairo_font_map_get_default())) == CAIRO_FONT_TYPE_FT;
	}
	rust::String switch_to_freetype() {
		auto map = pango_cairo_font_map_new_for_font_type(CAIRO_FONT_TYPE_FT);
		if (!map) return {};
		pango_cairo_font_map_set_default(PANGO_CAIRO_FONT_MAP(map));
		g_object_unref(map); // The thread's default map retains a reference.
		return font_map();
	}
}
