#include "configuration.hh"

#include "audio.hh"
#include "i18n.hh"
#include "performous-core/src/settings.rs.h"

#include <fmt/format.h>
#include <string>

#if 0 // Translation keys selected by the Rust settings formatter.
_("Enabled") _("Disabled") _("{:d} items")
#endif

Config config;

settings::Labels const& configLabels() {
	struct Host final : settings::Labels {
		rust::Vec<std::uint8_t> translate(rust::Slice<std::uint8_t const> key) const override {
			auto value = _(nativeText(key));
			rust::Vec<std::uint8_t> bytes;
			bytes.reserve(value.size());
			for (auto c: value) bytes.push_back(static_cast<std::uint8_t>(c));
			return bytes;
		}
		rust::String extended_count(rust::Str pattern, std::size_t count) const override {
			return fmt::format(fmt::runtime(std::string(pattern)), count);
		}
		devices::Discovery const& audio_apis() const override { return portaudio::apis(); }
	};
	static Host const host;
	return host;
}
