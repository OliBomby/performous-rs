#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <iterator>
#ifdef PERFORMOUS_SCRIPTED_FRAMES
#include <array>
#include <locale>
#endif
#include <memory>
#include <optional>
#include <regex>
#include <string>

struct UConverter;

namespace encoding {
	enum class Mapping: std::uint8_t;
	using Bytes = rust::Slice<std::uint8_t const>;

	// Preserve the native byte classifications and ECMAScript behavior.
	struct SortLocale {
		std::optional<std::regex> expression;

#ifdef PERFORMOUS_SCRIPTED_FRAMES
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
#endif
		void compile(rust::Str pattern) {
			expression.emplace(std::string(pattern), std::regex_constants::icase);
		}
		rust::Vec<std::uint8_t> replace(Bytes value, rust::Str format) const {
			rust::Vec<std::uint8_t> result;
			result.reserve(value.size());
			auto start = reinterpret_cast<char const*>(value.data());
			std::regex_replace(std::back_inserter(result), start, start + value.size(), expression.value(), std::string(format));
			return result;
		}
	};
	inline std::unique_ptr<SortLocale> sort_locale() { return std::make_unique<SortLocale>(); }

	struct Paragraph;
	struct Codecs;
	struct Search {
		virtual ~Search() = default;
		virtual Codecs const& codecs() const noexcept = 0;
		virtual void set_term(rust::Str term) = 0;
		virtual bool matches(Bytes text) = 0;
	};

	struct Converter {
		std::unique_ptr<UConverter, void(*)(UConverter*)> handle;
		explicit Converter(rust::Str name);
	};
	using Decoder = std::unique_ptr<Converter>;
	struct Codecs {
		virtual ~Codecs() = default;
		virtual rust::String guess(Bytes, bool& reliable) const = 0;
		virtual Decoder open(rust::Str name) const = 0;
		virtual rust::String decode(Bytes, Converter const&) const = 0;
		virtual rust::String mapped(Bytes, Decoder const&, Mapping) const = 0;
		virtual bool equal(Bytes, Decoder const&, Bytes, Decoder const&) const = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual Paragraph paragraph(Bytes, Converter const&) const = 0;
#endif
	};
}
