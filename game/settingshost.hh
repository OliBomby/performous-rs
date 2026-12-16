#pragma once

#include "rust/cxx.h"
#include <memory>

namespace devices { struct Session; struct Discovery; }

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
		virtual void configure(rust::Str key) = 0;
		virtual void fallback(rust::Str key) = 0;
		virtual void collators(rust::Str key) = 0;
	};

}
