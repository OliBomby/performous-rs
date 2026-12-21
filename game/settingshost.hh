#pragma once

#include "rust/cxx.h"
#include <memory>
#include <stdexcept>

namespace devices { struct Session; struct Discovery; }
#ifdef PERFORMOUS_SCRIPTED_FRAMES
namespace settings { struct Labels; }
#ifdef PERFORMOUS_CORE_ONLY
inline settings::Labels const& configLabels() { throw std::runtime_error("Missing desktop labels"); }
#else
settings::Labels const& configLabels();
#endif
#endif

namespace settings {
	struct Item;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
	struct Labels {
		virtual ~Labels() = default;
		virtual bool scripted_labels() const noexcept { return false; }
		virtual rust::Vec<std::uint8_t> translate(rust::Slice<std::uint8_t const>) const { return {}; }
		virtual devices::Discovery const& audio_apis() const = 0;
	};
#endif
	struct LocaleHost {
		virtual ~LocaleHost() = default;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual void add_path(rust::Slice<std::uint8_t const>) {}
		virtual void start_catalog() {}
		virtual void preload(rust::Str) {}
		virtual rust::String system_locale() const { return {}; }
		virtual void install_messages(rust::Str) {}
		virtual bool scripted_locale() const noexcept { return false; }
		virtual rust::String select_locale(rust::Str) { return {}; }
		virtual rust::String order(rust::Str, rust::Str) { return {}; }
#endif
		virtual void publish_collators(rust::Str search, rust::Str sort) = 0;
	};

}

namespace i18n {
#ifdef PERFORMOUS_CORE_ONLY
	inline std::unique_ptr<settings::LocaleHost> catalog() {
		throw std::runtime_error("Opening a locale catalog requires the desktop build");
	}
#else
	std::unique_ptr<settings::LocaleHost> catalog();
#endif
}
