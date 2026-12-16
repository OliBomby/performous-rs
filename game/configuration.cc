#include "configuration.hh"

#include "audio.hh"
#include "i18n.hh"
#include "performous-core/src/encoding.rs.h"

#if 0 // Translation keys selected by the Rust settings formatter.
_("Enabled") _("Disabled") _("{:d} items")
#endif

settings::Labels const& configLabels() {
	struct Host final : settings::Labels {
		rust::Vec<std::uint8_t> translate(rust::Slice<std::uint8_t const> key) const override {
			return encoding::owned_bytes(_(nativeText(key)));
		}
		devices::Discovery const& audio_apis() const override { return portaudio::apis(); }
	};
	static Host const host;
	return host;
}
