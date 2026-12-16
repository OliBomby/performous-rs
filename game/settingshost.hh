#pragma once

#include "rust/cxx.h"
#include <memory>
#include <stdexcept>
#ifdef _WIN32
#include <cstdlib>
#include <string>
#endif

namespace devices { struct Session; struct Discovery; }
namespace settings { struct Labels; }
#ifdef PERFORMOUS_CORE_ONLY
inline settings::Labels const& configLabels() { throw std::runtime_error("Missing desktop labels"); }
#else
settings::Labels const& configLabels();
#endif

namespace settings {
	struct Item;
	struct Labels {
		virtual ~Labels() = default;
		virtual rust::Vec<std::uint8_t> translate(rust::Slice<std::uint8_t const> key) const = 0;
		virtual rust::String extended_count(rust::Str, std::size_t count) const = 0;
		virtual devices::Discovery const& audio_apis() const = 0;
	};
	struct LocaleHost {
		virtual ~LocaleHost() = default;
		virtual void add_path(rust::Slice<std::uint8_t const>) = 0;
		virtual void start_catalog() = 0;
		virtual void preload(rust::Str key) = 0;
		virtual rust::String system_locale() const = 0;
		virtual void select_locale(rust::Str key) = 0;
		virtual void standard_order() = 0;
		virtual void search_order() = 0;
		virtual void install_messages(rust::Str key) = 0;
		virtual void publish_collators() = 0;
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
#ifdef _WIN32
	// Boost.Locale expects the CRT's narrow environment bytes on Windows.
	inline std::unique_ptr<std::string> catalog_root() {
		auto const* root = std::getenv("PERFORMOUS_ROOT");
		return root ? std::make_unique<std::string>(root) : nullptr;
	}
#endif
}
