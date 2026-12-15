#include "song.hh"

#include "assets.hh"
#include "configuration.hh"
#include "unicode.hh"

namespace {
	struct ChartLocale final: library::ChartText {
		encoding::Codecs const& codecs() const noexcept override { return UnicodeUtil::codecs(); }
		settings::Registry const& settings() const noexcept override { return *config.live; }

		rust::String decimal(double value, bool single) const override {
			return single ? fmt::format("{}", static_cast<float>(value)) : fmt::format("{}", value);
		}

		rust::String together() const override { return _("Together"); }
		rust::String language() const override { return i18n::locale()->getLanguage(); }
	};
}

fs::path songFolder(Song const& song) {
	return assets::path({song.folder.data(), song.folder.size()});
}

library::ChartText const& chartLocale() noexcept {
	static ChartLocale const instance;
	return instance;
}
