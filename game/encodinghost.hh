#pragma once

#include "rust/cxx.h"
#include <cstdint>
#include <memory>
#include <string>

struct UConverter;

namespace encoding {
	enum class Mapping: std::uint8_t;
	using Bytes = rust::Slice<std::uint8_t const>;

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
