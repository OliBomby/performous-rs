#pragma once

#include "encodinghost.hh"
#include <array>
#include <iterator>
#include <locale>
#include <optional>
#include <regex>

namespace encoding {
	// Reference for Rust article classification and replacement tests.
	struct SortLocale {
		std::optional<std::regex> expression;

		std::locale locale;
		bool current() const noexcept { return locale == std::locale(); }
		void alphabet(std::array<std::uint8_t, 256>& lower, std::array<bool, 256>& space) const {
			auto const& facet = std::use_facet<std::ctype<char>>(locale);
			for (std::size_t i = 0; i < lower.size(); ++i) {
				auto c = static_cast<char>(i);
				lower[i] = static_cast<std::uint8_t>(facet.tolower(c));
				space[i] = facet.is(std::ctype_base::space, c);
			}
		}
		void compile(rust::Str pattern) {
			expression.emplace(std::string(pattern), std::regex_constants::icase);
		}
		rust::Vec<std::uint8_t> replace(rust::Slice<std::uint8_t const> value, rust::Str format) const {
			rust::Vec<std::uint8_t> result;
			result.reserve(value.size());
			auto start = reinterpret_cast<char const*>(value.data());
			std::regex_replace(std::back_inserter(result), start, start + value.size(), expression.value(), std::string(format));
			return result;
		}
	};
	inline std::unique_ptr<SortLocale> sort_locale() { return std::make_unique<SortLocale>(); }
}
