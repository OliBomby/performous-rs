#include "configuration.hh"
#include "performous-core/src/catalog.rs.h"

library::ChartText const& chartLocale() noexcept {
	struct ChartLocale final: library::ChartText {
		void set_strength(bool sensitive) const override { catalog::set_strength(sensitive); }
		std::unique_ptr<encoding::Search> matcher() const override { return {}; }
		settings::Registry const& settings() const noexcept override { return config.get(); }
	};
	static ChartLocale const instance;
	return instance;
}
