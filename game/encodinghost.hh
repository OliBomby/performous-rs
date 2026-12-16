#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <string>

struct UConverter;

namespace encoding {
	enum class Mapping: std::uint8_t;
	using Bytes = rust::Slice<std::uint8_t const>;
	using Text = rust::Slice<std::uint16_t const>;
	using Output = rust::Slice<std::uint16_t>;
	using Wide = rust::Vec<std::uint16_t>;

	struct Paragraph;
	struct Codecs;
	struct Search {
		virtual ~Search() = default;
		virtual Codecs const& codecs() const noexcept = 0;
		virtual void set_term(Wide term) = 0;
		virtual bool matches(Wide text) = 0;
	};

	struct Converter {
		std::unique_ptr<UConverter, void(*)(UConverter*)> handle;
		explicit Converter(rust::Str name);
	};
	using Decoder = std::unique_ptr<Converter>;
	struct Codecs {
		virtual ~Codecs() = default;
		virtual Decoder open(rust::Str name) const = 0;
		virtual std::size_t convert(Bytes, Converter const&, Output) const = 0;
		virtual std::size_t map(Text, Output, Mapping, rust::Str locale) const = 0;
		virtual bool folded_equal(Text, Text) const = 0;
#ifdef PERFORMOUS_SCRIPTED_FRAMES
		virtual Paragraph paragraph(Text) const = 0;
#endif
	};
}
