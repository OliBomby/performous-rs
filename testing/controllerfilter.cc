#include "controllerhost.hh"
#include <regex>
#include <string>

namespace input {
	namespace {
		struct Expression final : NativePattern {
			explicit Expression(rust::Str text): pattern(std::string(text)) {}
			bool matches(rust::Slice<std::uint8_t const> name) const override {
				auto first = reinterpret_cast<char const*>(name.data());
				return std::regex_search(first, first + name.size(), pattern);
			}
			std::regex pattern;
		};
	}

	std::unique_ptr<NativePattern> compile_pattern(rust::Str expression) {
		return std::make_unique<Expression>(expression);
	}
}
