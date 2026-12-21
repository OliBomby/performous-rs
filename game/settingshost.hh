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
	struct LocaleHost {
		virtual ~LocaleHost() = default;
		virtual void add_path(rust::Slice<std::uint8_t const>) {}
		virtual void start_catalog() {}
		virtual void preload(rust::Str) {}
		virtual rust::String system_locale() const { return {}; }
		virtual void install_messages(rust::Str) {}
		virtual bool scripted_locale() const noexcept { return false; }
		virtual rust::String select_locale(rust::Str) { return {}; }
		virtual rust::String order(rust::Str, rust::Str) { return {}; }
		virtual void publish_collators(rust::Str search, rust::Str sort) = 0;
	};
#endif
}
