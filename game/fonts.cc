#include "texthost.hh"

#include <fontconfig/fontconfig.h>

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
}
